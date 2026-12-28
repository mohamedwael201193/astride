"""The measuring itself, tried without a server: python3 measure_test.py"""

import importlib.machinery
import importlib.util
import json
import struct
import sys
import tempfile
import time
import types
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import killed  # noqa: E402
import servers  # noqa: E402


def program(name):
    loader = importlib.machinery.SourceFileLoader(f"program_{name}", str(HERE / name))
    module = importlib.util.module_from_spec(importlib.util.spec_from_loader(loader.name, loader))
    loader.exec_module(module)
    return module


def packet(ports, what, kept=None):
    tcp = struct.pack("!HH", *ports) + bytes(16) + what
    frame = bytes(12) + b"\x08\x00" + b"\x45" + bytes(8) + b"\x06" + bytes(10) + tcp
    return struct.pack("<IIII", 0, 0, kept or len(frame), len(frame)) + frame[:kept]


class Packets(unittest.TestCase):
    def looked_through(self, *packets):
        with tempfile.NamedTemporaryFile(delete=False) as file:
            file.write(b"\xd4\xc3\xb2\xa1" + bytes(20) + b"".join(packets))
        found = program("measure").packets(file.name, b"word", {7410})
        Path(file.name).unlink()
        return found

    def test_the_word_is_found_wherever_it_is_and_the_machines_lines_are_known(self):
        many, _, on_lines, times, cut = self.looked_through(packet((7410, 1), b"a word, a word"), packet((22, 5), b"nothing"), packet((9, 7410), b"sealed"))
        self.assertEqual((many, times, cut), (3, 2, 0))
        self.assertEqual(on_lines, 54 + 14 + 54 + 6)

    def test_a_packet_that_was_not_kept_whole_is_said(self):
        self.assertEqual(self.looked_through(packet((7410, 1), b"a word", kept=55))[3:], (0, 1))


class Machine:
    """A machine as `killed` asks it, of which a test says what it does."""

    processors = 8
    lent = servers.Machine.lent

    def state(self):
        return {"lent": [{"by": "worker-1", "cpus": 2}, {"by": "worker-3", "cpus": 1}, {"by": "worker-2", "cpus": 2}]}


class Tries(unittest.TestCase):
    def one(self, looks, victim="worker-3"):
        one = killed.Try(Machine(), "compute", [], None, 1, False)
        one.lent = Machine().lent()
        one.victim = types.SimpleNamespace(name=victim)
        one.looks = types.SimpleNamespace(all=looks, last=looks[-1], over=True)
        return one

    def test_the_last_processors_are_lent_and_the_first_lenders_come_first(self):
        self.assertEqual(Machine().lent(), {"worker-1": [3, 4], "worker-3": [5], "worker-2": [6, 7]})

    def test_what_is_foretold_is_that_of_the_server_that_is_lost(self):
        full = {"at": 1, "away": [3, 5, 6], "if_lost": [{"programs": 1}, {"ends": "why"}, {"programs": 1}]}
        fewer = {"at": 2, "away": [3], "if_lost": [{"programs": 7}, {"programs": 7}]}
        one = self.one([full, fewer])
        one.foresees()
        self.assertEqual((one.foretold, one.there, one.seen_at), ({"ends": "why"}, [5], 1))

    def test_a_machine_is_on_all_servers_again_only_after_it_was_on_fewer(self):
        on = lambda at, lenders: {"at": at, "parted": lenders > 0, "lenders": lenders}
        one = self.one([on(9, 3), on(10.1, 3), on(10.2, 2), on(11, 0), on(12.5, 3), on(13, 3)])
        one.at, one.others = 10, [1, 2, 3]
        one.at = time.time() - 5
        for look in one.looks.all:
            look["at"] += one.at - 10
        self.assertAlmostEqual(one.is_again(60) - one.at, 2.5, places=3)

    def judged(self, ended=(), said_wrong=0, files="300 files read back, 0 missing, 0 differ", boot="same", counts=lambda id: range(1, 151), echo=lambda number: number, serial=range(1, 80)):
        """What is made of a loss after which this is what was seen."""
        one = self.one([{"at": 1}], "worker-2")
        lines = [(1.0, "8 programs began")]
        for id in range(8):
            numbers = list(counts(id))[:60 if id in ended else None]
            lines += [(1 + 0.05 * at, f"count {id} {number}") for at, number in enumerate(numbers)]
            lines += [(8.9, f"program {id} was ended by signal 9 after 3.00 s" if id in ended else f"program {id} went on to its end: 5 rounds, {said_wrong} wrong, said 150, longest round 20 ms")]
        one.machine.boot, one.machine.marks, one.machine.do = lambda: boot, lambda _: None, lambda *words, **_: (files, 0)
        one.machine.kernel_says = lambda _: ["check (5) ran on a worker that is lost, and is killed"]
        one.there, one.at, one.began, one.vmm = [6, 7], 5.0, 1.0, []
        process = lambda lines: types.SimpleNamespace(lines=lines, ends=lambda _: None, process=types.SimpleNamespace(poll=lambda: 0))
        line = killed.Echo.__new__(killed.Echo)
        line.back, line.broke = [1 + at / 10 for at in range(80)], None
        line.got = b"".join(b"%08d" % echo(number) for number in range(1, 80))
        one.on, one.echoes = {"echo at home": 0, "files": 3, "serial port": 6}, {"echo at home": line}
        one.load, one.files, one.device = process(sorted(lines, key=lambda one: one[0]) + [(9.0, "all ended")]), process([(4.0, "300")]), process([])
        one.serial = types.SimpleNamespace(numbers=lambda: list(serial))
        return one, one.did_go_on("same", "mark", "/x")

    def test_a_loss_after_which_all_is_there_cost_nothing(self):
        one, said = self.judged()
        self.assertEqual((one.bad, one.cost, one.confirmed, one.gone), ([], "nothing", 300, 0))
        self.assertIn("NOTHING; 8 of 8 programs", said)
        self.assertLess(max(one.still.values()), 0.3)

    def test_programs_that_ran_there_are_what_it_cost(self):
        one, said = self.judged({6})
        self.assertEqual((one.bad, one.cost, list(one.ended)), ([], "programs", ["program 6"]))
        self.assertIn("1 PROGRAMS: program 6 (processor 6)", said)

    def test_whatever_else_comes_of_a_loss_is_said(self):
        twice = lambda number: number - (number > 40)
        for what, given in [("ended and ran elsewhere: program 2", {"ended": {2, 6}}), ("8 words of memory found wrong", {"said_wrong": 1}), ("its kernel started anew", {"boot": "another"}),
                            ("files it had confirmed are gone", {"files": "300 files read back, 1 missing, 0 differ"}),
                            ("program 7: numbers not each once and in their turn: 40 after 40", {"counts": lambda id: [twice(one) if id == 7 else one for one in range(1, 151)]}),
                            ("program 3: numbers not each once and in their turn: 42 after 40", {"counts": lambda id: [one for one in range(1, 152) if id != 3 or one != 41][:150]}),
                            ("echo at home: numbers not each once", {"echo": twice}), ("serial port: numbers not each once and in their turn: 9 after 7", {"serial": [*range(1, 8), *range(9, 80)]}),
                            ("only 0 numbers came out of the serial port", {"serial": []})]:
            with self.subTest(what):
                bad = self.judged(**given)[0].bad
                self.assertTrue(any(what in one for one in bad), bad)

    def test_what_the_vmm_foretells_is_one_of_three(self):
        words = [killed.foretold_as(one)[0] for one in ({"nothing": True}, {"programs": 0}, {"programs": 2}, {"ends": "why"}, None)]
        self.assertEqual(words, ["nothing", "nothing", "programs", "machine", "not said"])

    def test_the_longest_silence_counts_from_the_last_answer_before_and_to_the_end(self):
        echo = killed.Echo.__new__(killed.Echo)
        echo.back = [1.0, 1.1, 1.2, 3.2, 3.3]
        self.assertAlmostEqual(echo.silence(1.0, 3.4), 2.0)
        self.assertAlmostEqual(echo.silence(3.2, 9.3), 6.0)
        self.assertAlmostEqual(echo.silence(4, 5), 1.0)


class Faults(unittest.TestCase):
    def test_a_fault_is_known_and_a_driver_that_is_installed_is_none(self):
        log = ["9p: Installing v9fs 9p2000 file system support", "rcu: INFO: rcu_sched self-detected stall on CPU", "BUG: kernel NULL pointer", "check (5) ran on a worker that is lost, and is killed",
               "EXT4-fs error (device vda): bad block"]
        self.assertEqual(servers.faults(log), [log[1], log[2], log[4]])


class Told(unittest.TestCase):
    def setUp(self):
        self.told = program("told")
        self.at = Path(tempfile.mkdtemp())
        (self.at / "results").mkdir()
        self.told.HERE, self.told.README = self.at, self.at / "README.md"
        sys.argv = ["told"]

    def result(self, name, numbers, text=""):
        (self.at / "results" / f"{name}.txt").write_text(f"{text}\nIn numbers: {numbers}\n")

    def readme(self, text):
        self.told.README.write_text(text, encoding="utf-8")

    def now(self):
        return self.told.README.read_text(encoding="utf-8")

    def test_numbers_are_put_in_and_put_in_once_more_change_nothing(self):
        self.result("order", "turns: 1234567; forbidden: 0; control seen: 5; word there and back us: 90")
        self.readme("a <!--order--><!--/--> b <!--order:control seen-->old<!--/-->")
        self.told.main()
        self.assertEqual(self.now(), "a <!--order-->1,234,567 turns, 0 outcomes that x86 forbids<!--/--> b <!--order:control seen-->5<!--/-->")
        sys.argv = ["told", "--check"]
        self.told.main()

    def test_a_number_written_by_hand_is_found(self):
        self.result("order", "turns: 5; forbidden: 0")
        self.readme("<!--order:turns-->6<!--/-->")
        sys.argv = ["told", "--check"]
        with self.assertRaisesRegex(SystemExit, "are not those of results"):
            self.told.main()

    def test_a_result_without_its_last_line_or_without_its_control_is_none(self):
        self.result("soak", "machines: 3; control: NOT FOUND")
        (self.at / "results/lost.txt").write_text("begun\n")
        self.readme("<!--lost:files lost-->0<!--/-->")
        with self.assertRaises(SystemExit) as says:
            self.told.main()
        self.assertIn("lost.txt does not end with its numbers", str(says.exception))
        self.assertIn("soak.txt says control: NOT FOUND", str(says.exception))
        self.assertIn(">0<", self.now())

    def test_every_program_is_in_the_table_the_losers_too(self):
        self.result("programs", "programs: 2; rounds: 3", "openssl           worker-0 10.0, worker-1 9.0, all 3.0: 3.00 times, gains; expected: gains\n"
                    "redis             worker-0 5.0, worker-1 6.0, all 50.0: 0.10 times, LOSES; expected: loses")
        table = self.told.programs()
        self.assertIn("| openssl, sha256, a process on each processor | 9 s | 3 s | **3.00×** |", table)
        self.assertIn("| redis, a server and its clients | 5 s | 50 s | 0.10× |", table)


class States(unittest.TestCase):
    def test_each_state_of_a_model_counts_once_and_nothing_else_does(self):
        states_in = program("measure").states_in
        for line, many in [("18813 states, every one gone through", 18813), ("34276 states with one far half, 750294 with two, every one gone through", 784570),
                           ("42521 worlds with 2 far, one that waits: every one gone through", 42521), ("5564 orders, in each of 498 states", 0), ("774 pairs of two steps, 927 of three, every order of each", 0)]:
            self.assertEqual(states_in(line), many, line)


class Results(unittest.TestCase):
    def test_a_file_has_its_name_only_once_it_is_whole(self):
        at = Path(tempfile.mkdtemp()) / "one.txt"
        say = servers.Result(at)
        say("half")
        self.assertFalse(at.exists())
        say.breaks("why")
        self.assertIn("BROKEN OFF: why", (at.parent / "one.txt.unfinished").read_text())
        say = servers.Result(at)
        say.ends(files_lost=0, servers=4)
        self.assertEqual(at.read_text().splitlines()[-1], "In numbers: files lost: 0; servers: 4")

    def test_no_measurement_beside_another_machine_or_on_a_busy_server(self):
        kept = servers.asked, servers.QUIET
        busy = types.SimpleNamespace(name="worker-0", memory=4 << 30, do=lambda what: ("9999999" if "Mem" in what else "0.31\n", 0))
        calm = types.SimpleNamespace(name="worker-1", memory=4 << 30, do=lambda what: ("9999999" if "Mem" in what else "0.30\n", 0))
        try:
            servers.asked = lambda *_: {"machines": [{"name": "web", "phase": "running", "id": "mch_1"}]}
            with self.assertRaisesRegex(servers.Stops, "other machines run here: web"):
                servers.quiet([calm], False, 0)
            servers.asked = lambda *_: json.loads('{"machines": [{"name": "old", "phase": "stopped", "id": "mch_2"}]}')
            self.assertEqual(servers.quiet([calm], False, 0), {"worker-1": 0.3})
            with self.assertRaisesRegex(servers.Stops, "more than 0.3 is no measurement"):
                servers.quiet([calm, busy], False, -1)
            calm.memory = 32 << 30
            with self.assertRaisesRegex(servers.Stops, "something was left behind there"):
                servers.quiet([calm], False, 0)
        finally:
            servers.asked, servers.QUIET = kept


if __name__ == "__main__":
    unittest.main()
