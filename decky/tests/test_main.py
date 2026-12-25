"""The backend against a stand-in for the agent: how it is called, and what comes of each answer."""

import asyncio
import json
import os
import stat
import sys
import tempfile
import types
import unittest
from pathlib import Path

decky = types.ModuleType("decky")
sys.modules["decky"] = decky
sys.path.insert(0, str(Path(__file__).parent.parent))
import main  # noqa: E402

STATUS = {"device": "deck", "online": True, "games": 1, "pending": 0, "conflicts": []}


class Backend(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        decky.DECKY_USER_HOME = self.tmp.name
        self.plugin = main.Plugin()

    def agent(self, script):
        path = Path(main.agent_path(self.tmp.name))
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("#!/bin/sh\n" + script)
        path.chmod(path.stat().st_mode | stat.S_IXUSR)

    def call(self, coroutine):
        return asyncio.run(coroutine)

    def test_the_status_is_the_agents(self):
        self.agent(f"[ \"$*\" = 'status --json' ] && echo '{json.dumps(STATUS)}'")
        answer = self.call(self.plugin.status("en"))
        self.assertEqual((answer["ok"], answer["status"]), (True, STATUS))

    def test_no_agent_and_an_old_one_are_told_apart(self):
        self.assertEqual(self.call(self.plugin.status("en"))["problem"], "missing")
        self.agent("echo '{\"device\": \"deck\"}'")
        self.assertEqual(self.call(self.plugin.status("en"))["problem"], "old")
        self.agent("echo oops")
        self.assertEqual(self.call(self.plugin.status("en"))["problem"], "failed")

    def test_a_game_is_passed_on_as_one_word_whatever_its_name(self):
        self.agent('printf "%s|" "$@"')
        answer = self.call(self.plugin.answer("en", "--It's; $HOME", "theirs", "v2"))
        self.assertEqual(answer["text"], "conflict|--seen=v2|--|--It's; $HOME|theirs|")

    def test_an_agent_that_cannot_check_the_shown_state_does_not_answer(self):
        self.agent("echo \"error: unexpected argument '--seen' found\" >&2; exit 2")
        answer = self.call(self.plugin.answer("en", "Hades", "mine", "v2"))
        self.assertEqual((answer["ok"], answer["problem"]), (False, "old"))

    def test_only_the_two_answers_reach_the_agent(self):
        self.agent("echo called")
        self.assertFalse(self.call(self.plugin.answer("en", "Hades", "--help", "v2"))["ok"])

    def test_the_agents_reason_comes_back(self):
        self.agent("echo 'Hades is running' >&2; exit 1")
        answer = self.call(self.plugin.sync("en"))
        self.assertEqual((answer["ok"], answer["text"]), (False, "Hades is running"))

    def test_the_agent_gets_its_own_environment(self):
        os.environ["LD_LIBRARY_PATH"] = "/decky"
        self.addCleanup(os.environ.pop, "LD_LIBRARY_PATH")
        self.agent('echo "$HOME|$SPIELSTAND_LANG|$LD_LIBRARY_PATH"')
        self.assertEqual(self.call(self.plugin.sync("de"))["text"], f"{self.tmp.name}|de|")

    def test_an_agent_that_hangs_is_asked_to_end_not_killed(self):
        ended = Path(self.tmp.name) / "ended"
        self.agent(f"trap 'touch {ended}; exit 0' TERM\nwhile :; do sleep 0.05; done")
        answer = self.call(main.run(self.tmp.name, "en", ["sync"], 0.5))
        self.assertEqual(answer["problem"], "timeout")
        self.assertTrue(ended.exists())


if __name__ == "__main__":
    unittest.main()
