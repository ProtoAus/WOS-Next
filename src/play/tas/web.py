# SPDX-License-Identifier: GPL-2.0-or-later
"""The original WOS TAS service. Public reads have no cookies. Upload uses
its own Steam sign-in and real multipart form in an isolated browser session.
No login or CSRF data passes through the game or its logs.
"""
import base64
import json
import re
import signal
import sys
from urllib import request
from urllib.parse import urlsplit

ROOT = 'https://play.proto.bar/tasup/'


class NoRedirect(request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def read(path, limit):
    signal.alarm(20)
    client = request.build_opener(request.ProxyHandler({}), NoRedirect())
    with client.open(ROOT + path, timeout=12) as r:
        data = r.read(limit + 1)
        if r.status != 200 or not data or len(data) > limit:
            raise ValueError('bad reply')
        return data


def course(name, track, leg):
    if not 0 <= leg <= 63 or (leg and track):
        raise ValueError('bad stage')
    return f'board?map={name}&track={track}' + (f'&leg={leg}' if leg else '')


def standings(name, track, leg):
    doc = json.loads(read('api/' + course(name, track, leg), 1 << 20))
    # Old servers can ignore an unknown parameter and return Main. A stage
    # preview must be explicitly identified by both the page and its runs.
    if doc.get('leg', 0) != leg:
        raise ValueError('wrong stage')
    rows = doc['runs']
    if (doc['ok'], doc['map'], doc['track']) != (1, name, track) or not isinstance(rows, list) or len(rows) > 100:
        raise ValueError('wrong board')
    for r in rows:
        if (r['map'], r['track'], r.get('leg', 0), r['state']) != (name, track, leg, 'shown'):
            raise ValueError('wrong course')
    return rows


def board(name, track, leg):
    for r in standings(name, track, leg):
        who = ' '.join(r['name'].split())[:64] or 'Surfer'
        print(int(r['id']), int(r['ticks']), int(r['uploaded']), who, sep='\t')


def upload(name, track, leg, data):
    if leg:
        # Older servers ignore leg in URLs. Don't offer a Main form instead.
        try:
            standings(name, track, leg)
        except (OSError, ValueError, KeyError, TypeError):
            print('unsupported')
            return
        finally:
            signal.alarm(0)
    import gi
    gi.require_version('Gtk', '4.0')
    gi.require_version('WebKit', '6.0')
    from gi.repository import Gtk, WebKit, GLib

    # The file is the exact Finder replay supplied over stdin, never a path.
    # FormData, authentication, confirmation and verdict stay on the WOS site.
    route = f'Stage {leg}' if leg else f'Bonus {track}' if track else 'Main'
    title = f'{name}  /  {route}'
    win = Gtk.Window(title='World of Surf  /  Public TAS', default_width=980, default_height=740)
    layout = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
    info = Gtk.Label(label=title, wrap=True, margin_top=10, margin_bottom=10)
    view = WebKit.WebView(network_session=WebKit.NetworkSession.new_ephemeral(), vexpand=True)
    # Keep the real sign-in origin in native UI. Neither server-provided
    # player names nor replay data are interpreted as HTML or JavaScript.
    origin = Gtk.Label(label=urlsplit(ROOT).hostname, selectable=True)
    def location(web, _):
        url = urlsplit(web.get_uri() or '')
        origin.set_text(f'{url.scheme}://{url.netloc}')
    view.connect('notify::uri', location)
    layout.append(origin)
    layout.append(info)
    layout.append(view)
    win.set_child(layout)
    loop = GLib.MainLoop()
    result = 'cancelled'
    sending = False
    post = ROOT + 'upload'
    home = ROOT + course(name, track, leg)
    filename = f'{name}-stage-{leg}.rec' if leg else f'{name}-{track}.rec'
    rec = base64.b64encode(data).decode('ascii')
    attach = '''(() => {
        if (![HOME,ROOT].includes(location.href)) return 'skip';
        const form = Array.from(document.forms).find(f => f.action === POST && f.method === 'post');
        if (!form) return 'login';
        const transfer = new DataTransfer();
        transfer.items.add(new File([atob(REPLAY)], FILENAME, {type:'text/plain'}));
        form.elements.rec.files = transfer.files;
        form.elements.tool.value = 'WOS-Next Surf Finder';
        form.scrollIntoView({block:'center'});
        return form.elements.rec.files.length === 1 ? 'ready' : 'error';
    })()'''
    for token, value in [('HOME', home), ('ROOT', ROOT), ('POST', post),
                         ('FILENAME', filename), ('REPLAY', rec)]:
        attach = attach.replace(token, json.dumps(value))

    def done(message):
        nonlocal result
        result = message
        loop.quit()

    def policy(view, decision, kind):
        nonlocal sending, result
        if kind == WebKit.PolicyDecisionType.NAVIGATION_ACTION:
            action = decision.get_navigation_action()
            req = action.get_request()
            url = urlsplit(req.get_uri())
            if (url.scheme, url.netloc) != (urlsplit(ROOT).scheme, urlsplit(ROOT).netloc) and not (
                url.scheme == 'https' and url.netloc in ('steamcommunity.com', 'store.steampowered.com', 'login.steampowered.com')
            ):
                decision.ignore()
                return True
            if req.get_uri() == post and req.get_http_method() == 'POST':
                sending = True
                result = 'unknown'
                info.set_text(f'{title}   •   Waiting for the WOS checker…')
        return False

    def evaluate(script, callback):
        def returned(web, task, _):
            try:
                callback(web.evaluate_javascript_finish(task).to_string())
            except GLib.Error:
                done('unknown' if sending else 'error')
        view.evaluate_javascript(script, -1, 'wos-tas', None, None, returned, None)

    def attached(state):
        if state == 'login':
            info.set_text(f'{title}   •   Sign in with Steam on WOS to attach this TAS.')
        elif state == 'ready':
            info.set_text(f'{title}   •   Run attached. Choose Upload to publish under the account shown below.')
        elif state != 'skip':
            done('error')

    def loaded(web, event):
        nonlocal result, sending
        if event != WebKit.LoadEvent.FINISHED:
            return
        url = web.get_uri()
        match = re.fullmatch(re.escape(ROOT) + r'run/([1-9][0-9]{0,18})', url)
        if sending and match:
            def verdict(state):
                if state in ('held', 'shown'):
                    done(state + ' ' + match[1])
                else:
                    done('unknown')
            evaluate('''location.href === %s ? document.querySelector('.b.shown,.b.held')?.classList[1] : '' ''' % json.dumps(url), verdict)
        elif sending and url == post:
            # Keep the WOS rejection and its reasons visible until close.
            sending = False
            result = 'refused'
            info.set_text('Not published. See WOS reply below; close this window to return.')
        elif url in (ROOT, home):
            evaluate(attach, attached)

    def failed(*args):
        done('unknown' if sending else 'error')
        return True

    view.connect('load-changed', loaded)
    view.connect('load-failed', failed)
    view.connect('decide-policy', policy)
    view.connect('web-process-terminated', failed)
    win.connect('close-request', lambda *_: loop.quit())
    win.present()
    view.load_uri(home)
    loop.run()
    print(result)


def main(action, name, route):
    if not re.fullmatch('[a-z0-9_][a-z0-9_-]{0,63}', name):
        raise ValueError('bad map')
    track = int(route)
    if not 0 <= track <= 99:
        raise ValueError('bad track')
    if action == 'board':
        board(name, track, int(sys.argv[4]))
    elif action == 'watch':
        rid = int(sys.argv[5])
        sys.stdout.buffer.write(read(f'run/{rid}.rec', 8 << 20))
    elif action == 'upload':
        data = sys.stdin.buffer.read((8 << 20) + 1)
        if not data.startswith(b'FTESURF-REC ') or len(data) > 8 << 20 or not data.isascii():
            raise ValueError('bad replay')
        upload(name, track, int(sys.argv[4]), data)
    else:
        raise ValueError('bad action')


if __name__ == '__main__':
    main(*sys.argv[1:4])
