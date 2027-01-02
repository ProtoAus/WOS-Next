# Rules for AI agents

Several agents work on this game at the same time. These are the owner's rules.

## 1. Work in your own worktree

Never edit or build in the main `WOS-Next` folder. Make your own copy first, with a task name nobody else uses:

```sh
cd WOS-Next
git fetch origin
git worktree add --detach ../FTESurf-worktrees/TASK/next origin/main
cd ../FTESurf-worktrees/TASK/next
```

If there is a `COORDINATION.md` in the folder above `WOS-Next`, read it first and add what you are working on.

## 2. Push to main when you are done

Done means it builds and its tests pass. Then push it, without waiting to be asked. Do not leave finished work uncommitted, and do not copy it into the main folder instead.

```sh
git add FILE FILE          # only your own files, never "git add -A"
git commit
git fetch origin
git rebase origin/main     # new changes came in? build and test again
git push origin HEAD:main
```

- Push refused? Fetch, rebase and try again. Never force.
- This repository is public. No keys, player data or private server details.
- Then bring the main folder up to date: `git -C ../../../WOS-Next merge --ff-only origin/main`. If Git refuses because of somebody's unfinished files, leave them alone and say so in `COORDINATION.md`.

## 3. Put it live

When the owner asks for an update or a change, they want it: on main **and** on the servers, and in a game release if players need one to get it. Asking for it was the yes. Do not ask "do you want it on the server?".

- Test it first, and have a way back to the old version ready.
- A step needs the owner's password? Finish everything else, then give them the one command to run.
- Say in `COORDINATION.md` what is live now.

## 4. Clean up after yourself

- Stop every program you started.
- Delete your temporary files and test copies.
- Remove your worktree. This also deletes its builds, saves and recordings, so copy out anything worth keeping first:

```sh
cd ../../../WOS-Next
git worktree remove ../FTESurf-worktrees/TASK/next
```

- Made a branch? Delete it too.
- Git refuses to remove it? Something in there is not pushed. Look at it, do not force.
- Mark your entry in `COORDINATION.md` as finished.
- Only delete what you made yourself.

**Cannot finish?** Commit what you have in your worktree, keep it, and write in `COORDINATION.md` where it is and what is missing.

## README.md

Keep it to the simple build steps. Features, options and links go in the other documents.
