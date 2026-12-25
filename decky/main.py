"""The plugin's backend: runs the Spielstand agent's command line as the Deck's user.

It holds no rules of its own. What may be loaded, and that everything is backed up first, is
decided by the agent, the same as for its service and the command line.
"""

import asyncio
import json
import os

import decky

# A sync of every game over a slow line; an answer to a conflict moves one game at most.
SYNC_SECONDS = 1800
ANSWER_SECONDS = 600
STATUS_SECONDS = 30
# The exit code of the agent's command line for an option it does not know: it did nothing.
UNKNOWN_OPTION = 2


def agent_path(home: str) -> str:
    """Where the install script puts the agent (install/install.sh)."""
    return os.path.join(home, ".local", "bin", "spielstand-agent")


def environment(home: str, lang: str) -> dict:
    """Only what the agent needs. Decky's own LD_LIBRARY_PATH would give it the wrong libraries.

    No session bus: in gaming mode nobody sees the agent's questions, which would then hold up a
    sync for a minute each; an open conflict is shown in the plugin instead.
    """
    return {
        "HOME": home,
        "PATH": "/usr/local/bin:/usr/bin:/bin",
        "SPIELSTAND_LANG": "de" if lang == "de" else "en",
        "DBUS_SESSION_BUS_ADDRESS": "unix:path=/nonexistent",
        "RUST_LOG": "warn",
    }


async def run(home: str, lang: str, args: list, seconds: float) -> dict:
    """The agent's exit and output. Never raises: the page shows `problem` instead."""
    try:
        process = await asyncio.create_subprocess_exec(
            agent_path(home),
            *args,
            stdin=asyncio.subprocess.DEVNULL,
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.PIPE,
            env=environment(home, lang),
            cwd=home,
        )
    except OSError as e:
        missing = isinstance(e, FileNotFoundError)
        return {"ok": False, "problem": "missing" if missing else "failed", "text": str(e)}
    talk = asyncio.ensure_future(process.communicate())
    done, _ = await asyncio.wait({talk}, timeout=seconds)
    if not done:
        # SIGTERM, not SIGKILL: the agent ends between two writes (crates/agent/src/stop.rs).
        process.terminate()
        await talk
        return {"ok": False, "problem": "timeout", "text": ""}
    out, err = (part.decode("utf-8", "replace").strip() for part in talk.result())
    if process.returncode == UNKNOWN_OPTION:
        return {"ok": False, "problem": "old", "text": ""}
    if process.returncode != 0:
        return {"ok": False, "problem": "failed", "text": err or out}
    return {"ok": True, "problem": None, "text": out}


class Plugin:
    async def status(self, lang: str) -> dict:
        result = await run(decky.DECKY_USER_HOME, lang, ["status", "--json"], STATUS_SECONDS)
        if not result["ok"]:
            return result
        try:
            status = json.loads(result["text"])
        except ValueError:
            return {"ok": False, "problem": "failed", "text": result["text"][:200]}
        # An agent from before this plugin does not say which conflicts are open.
        if "conflicts" not in status:
            return {"ok": False, "problem": "old", "text": ""}
        return {"ok": True, "problem": None, "text": "", "status": status}

    async def sync(self, lang: str) -> dict:
        return await run(decky.DECKY_USER_HOME, lang, ["sync"], SYNC_SECONDS)

    async def answer(self, lang: str, game: str, keep: str, seen: str) -> dict:
        """`seen` is the other state the page showed. If another PC has uploaded since, the agent
        refuses, and one from before `--seen` is called old: it would answer about a state that
        nobody has looked at.
        """
        if keep not in ("mine", "theirs"):
            return {"ok": False, "problem": "failed", "text": keep}
        args = ["conflict", f"--seen={seen}", "--", game, keep]
        return await run(decky.DECKY_USER_HOME, lang, args, ANSWER_SECONDS)
