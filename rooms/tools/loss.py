# SPDX-License-Identifier: GPL-2.0-or-later
"""In-process loopback link for tests. No kernel changes; packets stay opaque."""
import heapq
import random
import selectors
import socket
import time


class Link:
    def __init__(self, target, ports, loss=.03):
        self.selector = selectors.DefaultSelector()
        self.packets = self.drops = 0
        self.payload = self.forwarded = 0
        self.loss = loss
        self.rng = random.Random(1231)
        self.queue = []
        self.stop = False
        self.clients = {}
        self.target = ('127.0.0.1', target)
        for port in ports:
            front, back = socket.socket(type=socket.SOCK_DGRAM), socket.socket(type=socket.SOCK_DGRAM)
            for s, p in ((front, port), (back, 0)):
                s.bind(('127.0.0.1', p))
                s.setblocking(False)
            self.selector.register(front, selectors.EVENT_READ, (back, True))
            self.selector.register(back, selectors.EVENT_READ, (front, False))

    def run(self):
        try:
            while not self.stop:
                now = time.monotonic()
                while self.queue and self.queue[0][0] <= now:
                    _, _, sock, address, data = heapq.heappop(self.queue)
                    sock.sendto(data, address)
                wait = min(.02, self.queue[0][0] - now) if self.queue else .02
                for key, _ in self.selector.select(wait):
                    data, source = key.fileobj.recvfrom(65536)
                    peer, outbound = key.data
                    if outbound:
                        self.clients[key.fileobj] = source
                        address = self.target
                    elif source == self.target:
                        address = self.clients[peer]
                    else:
                        continue
                    self.packets += 1
                    self.payload += len(data)
                    if not outbound:
                        self.forwarded += len(data)
                    if self.rng.random() < self.loss or len(self.queue) >= 4096:
                        self.drops += 1
                        continue
                    when = time.monotonic() + self.rng.uniform(.005, .065)
                    heapq.heappush(self.queue, (when, self.packets, peer, address, data))
        finally:
            for key in list(self.selector.get_map().values()):
                key.fileobj.close()
            self.selector.close()
