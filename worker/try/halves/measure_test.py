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
import night  # noqa: E402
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
        one.victims, one.lost = [types.SimpleNamespace(name=victim)], victim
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

    def lines(self, ended=(), wrong=0, counts=lambda id, round_: f"{id * 1000 + round_:x}", many=150):
        """What eight programs say in a run in which these were ended."""
        lines = [(1.0, "8 programs began")]
        for id in range(8):
            rounds = many if id not in ended else 60
            lines += [(1 + 0.05 * at, f"count {id} {at + 1} {counts(id, at + 1)}") for at in range(rounds)]
            lines += [(8.9, f"program {id} was ended by signal 9 after 3.00 s" if id in ended else f"program {id} went on to its end: {many} rounds, sum {counts(id, many)}, {wrong} wrong, longest round 20 ms")]
        return [*sorted(lines, key=lambda one: one[0]), (9.0, "all ended")]

    def judged(self, files="300 files read back, 0 missing, 0 differ", boot="same", echo=lambda number: number, serial=range(1, 80), foretold=0, broke=False, sessions=0, lose=(), **said):
        """What is made of a loss after which this is what was seen."""
        one = self.one([{"at": 1}], "worker-2")
        one.machine.boot, one.machine.marks, one.machine.do = lambda: boot, lambda _: None, lambda *words, **_: (files, 0)
        one.machine.kernel_says = lambda _: ["check (5) ran on a worker that is lost, and is killed"]
        one.there, one.at, one.began, one.vmm, one.foretold = [6, 7], 5.0, 1.0, [], {"programs": foretold}
        one.right = killed.Said(self.lines())
        process = lambda lines: types.SimpleNamespace(lines=lines, ends=lambda _: None, process=types.SimpleNamespace(poll=lambda: sessions))
        line = killed.Echo.__new__(killed.Echo)
        line.sent, line.back, line.broke = 79, [1 + at / 10 for at in range(80)], None
        line.got = b"".join(b"%08d" % echo(number) for number in range(1, 80))
        one.on, one.echoes = {"echo at home": 0, "files": 3, "serial port": 6}, {"echo at home": line}
        lines = [one for one in self.lines(**said) if one[1] not in lose]
        one.load = types.SimpleNamespace(lines=lines[:40] if broke else lines, kept=lambda: lines, broke=lambda: broke)
        one.files, one.device = process([(4.0, "300")]), process([])
        one.serial = types.SimpleNamespace(numbers=lambda: list(serial))
        return one, one.did_go_on("same", "mark", "/x")

    def test_a_loss_after_which_all_is_there_cost_nothing(self):
        one, said = self.judged()
        self.assertEqual((one.bad, one.cost, one.confirmed, one.gone), ([], "nothing", 300, 0))
        self.assertIn("s 8 of 8 programs went on to their end, and each of their 1200 lines", said)

    def test_programs_that_were_foretold_are_what_it_cost(self):
        one, said = self.judged(ended={6}, foretold=1)
        self.assertEqual((one.bad, one.cost, list(one.ended)), ([], "programs", ["program 6"]))
        self.assertIn("1 PROGRAMS: program 6 (processor 6)", said)

    def test_a_session_that_breaks_is_no_program_that_is_lost(self):
        one, said = self.judged(broke=True)
        self.assertEqual((one.bad, one.cost, one.broken), ([], "connections", ["the vx session of the programs"]))
        self.assertIn("each of their 1200 lines", said)
        self.assertEqual(self.judged(sessions=killed.SESSION)[0].cost, "connections")

    def test_whatever_else_comes_of_a_loss_is_said(self):
        right = lambda id, round_: f"{id * 1000 + round_:x}"
        for what, given in [("ended and ran elsewhere: program 2", {"ended": {2, 6}, "foretold": 2}), ("8 words found wrong", {"wrong": 1}), ("its kernel started anew", {"boot": "another"}),
                            ("1 programs ended and 0 were foretold", {"ended": {6}}), ("files it had confirmed are gone", {"files": "300 files read back, 1 missing, 0 differ"}),
                            ("program 7 SAID OTHER THAN WITHOUT A LOSS: line 41 is", {"counts": lambda id, round_: "bad" if (id, round_) == (7, 41) else right(id, round_)}),
                            ("program 3 SAID OTHER THAN WITHOUT A LOSS: line 41 is", {"lose": ("count 3 41 be1",)}),
                            ("program 3 SAID OTHER THAN WITHOUT A LOSS: 149 lines and not 150", {"lose": (f"count 3 150 {right(3, 150)}",)}),
                            ("program 5 SAID OTHER THAN WITHOUT A LOSS", {"counts": lambda id, round_: "bad" if (id, round_) == (5, 150) else right(id, round_), "lose": ("count 5 150 bad",)}),
                            ("echo at home: numbers not each once", {"echo": lambda number: number - (number > 40)}), ("serial port: numbers not each once and in their turn: 9 after 7", {"serial": [*range(1, 8), *range(9, 80)]}),
                            ("only 0 numbers came out of the serial port", {"serial": []})]:
            with self.subTest(what):
                bad = self.judged(**given)[0].bad
                self.assertTrue(any(what in one for one in bad), bad)

    def test_a_machine_that_ends_is_as_it_should_be_only_if_that_was_foretold(self):
        starts_again, killed.starts_again = killed.starts_again, lambda _: 2.0
        try:
            for foretold, bad in (({"programs": 0}, ["the machine ended, and it was foretold that nothing is lost"]), ({"ends": "its memory was there alone"}, [])):
                one = self.judged()[0]
                one.bad, one.foretold, one.machine.why = [], foretold, lambda: "it lost a server"
                one.did_end(7.0, "/x")
                self.assertEqual(one.bad, bad)
        finally:
            killed.starts_again = starts_again

    def test_what_the_vmm_foretells_is_one_of_three(self):
        words = [killed.foretold_as(one)[0] for one in ({"nothing": True}, {"programs": 0}, {"programs": 2}, {"ends": "why"}, None)]
        self.assertEqual(words, ["nothing", "nothing", "programs", "machine", "not said"])

    def test_the_longest_silence_counts_from_the_last_answer_before_and_to_the_end(self):
        echo = killed.Echo.__new__(killed.Echo)
        echo.back = [1.0, 1.1, 1.2, 3.2, 3.3]
        self.assertAlmostEqual(echo.silence(1.0, 3.4), 2.0)
        self.assertAlmostEqual(echo.silence(3.2, 9.3), 6.0)
        self.assertAlmostEqual(echo.silence(4, 5), 1.0)


class Marathon(unittest.TestCase):
    def test_a_word_that_check_finds_wrong_ends_the_run(self):
        one = types.SimpleNamespace(into=Path(tempfile.mkdtemp()), began=time.time() - 90)
        says = lambda text: (one.into / "check.txt").write_text(text) and None or program("marathon").Marathon.adds_say(one)
        self.assertIsNone(says("1 s, 0 wrong\n2 s, 0 wrong\n"))
        self.assertEqual(says("1 s, 0 wrong\n2 s, 3 wrong\n"), "check: 3 wrong")
        self.assertEqual(says("nothing of the kind\n"), "check says nothing")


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

    def test_what_all_losses_of_a_result_cost_is_said_and_the_worst_loudest(self):
        kind = lambda name, *many: "; ".join(f"{name} {what}: {number}" for what, number in zip(("losses", "cost nothing", "cost connections", "cost programs", "cost the machine", "not known"), many))
        self.result("lost", f"{kind('counts', 9, 9, 0, 0, 0, 0)}; {kind('holds', 8, 7, 1, 0, 0, 0)}; programs that said other than without a loss: 0")
        self.assertEqual(self.told.lost("lost"), "17 losses: 16 cost nothing, 1 a connection")
        self.result("reset", f"{kind('counts', 2, 1, 0, 0, 1, 0)}; programs that said other than without a loss: 1")
        self.assertEqual(self.told.lost("reset"), "2 losses: 1 cost nothing, 1 the machine; 1 PROGRAMS SAID OTHER THAN WITHOUT A LOSS")

    def test_a_result_in_which_something_is_not_as_it_should_be_does_not_pass(self):
        self.result("lost", "counts losses: 9; not as they should be: 1")
        self.readme("")
        with self.assertRaises(SystemExit) as why:
            self.told.main()
        self.assertIn("results/lost.txt: 1 not as they should be", str(why.exception))

    def test_what_was_not_as_it_should_be_is_said_in_its_place(self):
        kind = "; ".join(f"counts {what}: {many}" for what, many in (("losses", 9), ("cost nothing", 9), ("cost connections", 0), ("cost programs", 0), ("cost the machine", 0), ("not known", 0)))
        self.result("lost", f"{kind}; programs that said other than without a loss: 0; not as they should be: 1", "    NOT AS IT SHOULD BE: it answered only after 4 s")
        self.readme("<!--lost--><!--/-->")
        self.told.main()
        self.assertIn("9 losses: 9 cost nothing, 1 not as they should be: 1× it answered only after 4 s", self.now())

    def test_a_home_that_dies_is_said_as_it_is(self):
        self.result("home", "cuts: 20; machines lost: 20; ran again by themselves: 19; ran again after s middle: 30; ran again after s most: 95; files confirmed: 5000; files missing: 1; files differ: 0")
        self.assertIn("20 machines gone, with every program in them. 19 started again by themselves", self.told.home())
        self.assertIn("Of 5,000 files they had confirmed to be on the disk 1 were missing", self.told.home())

    def test_the_curve_has_every_number_of_servers(self):
        self.result("curve", "servers: 3; on 2 times after the ramp: 1.90; on 2 percent: 95; on 3 times after the ramp: 2.80; on 3 percent: 93")
        self.assertIn("| Work done once spread | 1 | 1.90× | 2.80× |", self.told.curve())

    def test_what_is_slower_every_day_is_in_the_table(self):
        self.result("daily", "exec 0 on one ms: 20; exec 0 on all ms: 30; exec 0 on all longest ms: 90; lines 8 on one ms: 50; lines 8 on all ms: 400; slower on all: 2")
        self.assertIn("| an `exec` | 20 ms | 30 ms | 1.5× as long |\n| 400 lines of output, while 8 programs compute | 50 ms | 400 ms | 8.0× as long |", self.told.daily())

    def test_every_program_is_in_the_table_the_losers_too(self):
        self.result("programs", "programs: 2; rounds: 3", "openssl           worker-0 10.0, worker-1 9.0, all 3.0: 3.00 times, gains; expected: gains\n"
                    "redis             worker-0 5.0, worker-1 6.0, 8 at once 4.0, all 50.0: 0.10 times, LOSES; expected: loses")
        table = self.told.programs()
        self.assertIn("| openssl, sha256, a process on each processor | 9 s |  | 3 s | **3.00×** |", table)
        self.assertIn("| redis, a server and its clients | 5 s | 4 s | 50 s | 0.10× |", table)


class Night(unittest.TestCase):
    def test_what_fails_is_tried_once_more_and_what_is_missing_is_said(self):
        into, begun = Path(tempfile.mkdtemp()), []
        ends = {"speed": [0], "daily": [1], "memory": [None, 0], "asked": [None, None]}

        def tried(name, words, minutes, into, say):
            begun.append((name, words))
            code = ends[name].pop(0)
            return code is not None, code

        kept = night.tried, night.cleared, night.run, night.until
        try:
            night.tried, night.cleared, night.run, night.until = tried, lambda: None, lambda *_: ("", 1), lambda *_, **__: True
            given = types.SimpleNamespace(into=into, hours=5, sources=False, only=["speed", "daily", "memory", "asked"], after=None)
            with self.assertRaises(SystemExit) as says:
                night.everything(given)
        finally:
            night.tried, night.cleared, night.run, night.until = kept
        self.assertEqual([name for name, _ in begun], ["speed", "daily", "memory", "asked", "memory", "asked"])
        self.assertEqual(says.exception.code, True)
        last = (into / "all.txt").read_text().splitlines()[-1]
        self.assertIn("3 of 4 are there", last)
        self.assertIn("MISSING: asked; not all as it should be in: daily", last)

    def test_the_words_of_the_night_are_words_of_measure(self):
        text = (HERE / "measure").read_text(encoding="utf-8")
        for _, words, _ in night.LIST + night.SOURCES:
            self.assertIn(f'"{words.split()[0]}": ', text)
            for option in [word for word in words.split() if word.startswith("--")]:
                self.assertIn(f'"{option}"', text)


class States(unittest.TestCase):
    def test_each_state_of_a_model_counts_once_and_nothing_else_does(self):
        states_in = program("measure").states_in
        for line, many in [("18813 states, every one gone through", 18813), ("34276 states with one far half, 750294 with two, every one gone through", 784570),
                           ("42521 worlds with 2 far, one that waits: every one gone through", 42521), ("14 scenes, 5021 states, every one gone through", 5021), ("5564 orders, in each of 498 states", 0), ("774 pairs of two steps, 927 of three, every order of each", 0)]:
            self.assertEqual(states_in([line]), many, line)

    def test_a_test_that_goes_through_a_part_of_the_programs_of_another_adds_nothing(self):
        lines = ["33 times some programs of home and one, 700 states", "9 times some programs of home and two, 90 states", "99 times some programs of home and one, 2100 states", "14 scenes, 5 states, every one gone through"]
        self.assertEqual(program("measure").states_in(lines), 2100 + 90 + 5)


class Flight(unittest.TestCase):
    def test_each_program_is_as_it_says_at_its_end_or_as_far_as_it_came(self):
        measure = program("measure")
        live = "began 1798.250\n10.0 5.00 5.00\n5.0 5.00 0.00\n12.0 5.00 7.00\n"
        self.assertEqual(measure.by_program(live), [[5, 5, 5], [5, 0, 7]])
        self.assertEqual(measure.by_program(live + "2 programs: 9.0 thousand passes a second for 0.3 s, and ended after 0.30 s\nprogram 0: 5.00 5.00 5.00\nprogram 1: 5.00 1.00 7.00\n"), [[5, 5, 5], [5, 1, 7]])
        self.assertEqual(measure.by_program(""), [])
        self.assertEqual((measure.longest_gap([5, 0, 0, 3, 0]), measure.longest_gap([1, 2])), (0.2, 0))


class Speed(unittest.TestCase):
    def test_the_ramp_ends_when_a_whole_second_is_as_fast_as_what_follows(self):
        measure = program("measure")
        out = "8 programs: 90.0 thousand passes a second for 4.0 s, and ended after 4.00 s\nbegan 1798.250\n" + ("20.0 " * 10 + "\n") + ("100.0 " * 10 + "\n") * 3
        did = measure.tenths(out)
        self.assertEqual((len(did), measure.passes(out)), (40, 90.0))
        self.assertAlmostEqual(measure.ramp(did, 100), 0.9)
        self.assertIsNone(measure.ramp([1.0] * 40, 100))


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
            calm.memory = 64 << 30
            with self.assertRaisesRegex(servers.Stops, "something was left behind there"):
                servers.quiet([calm], False, 0)
        finally:
            servers.asked, servers.QUIET = kept


if __name__ == "__main__":
    unittest.main()
