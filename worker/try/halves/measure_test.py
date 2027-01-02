"""The measuring itself, tried without a server: python3 measure_test.py"""

import contextlib
import importlib.machinery
import importlib.util
import json
import shutil
import struct
import sys
import tempfile
import time
import types
import unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import beside  # noqa: E402
import goes_back  # noqa: E402
import held  # noqa: E402
import known  # noqa: E402
import killed  # noqa: E402
import larger  # noqa: E402
import night  # noqa: E402
import postgres  # noqa: E402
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


class Larger(unittest.TestCase):
    """What is made of a large machine that is filled and read while a server is lost."""

    SAID = ["round 1, each writes its own: 0.10 GiB/s, wrong 0, the longest MiB took 0.90 s", "round 1, each reads its own: 9.00 GiB/s, wrong 0, the longest MiB took 0.01 s",
            "round 1, each reads the next one's: 0.20 GiB/s, wrong 3, the longest MiB took 2.50 s", "round 2, each writes its own: 0.40 GiB/s, wrong 3", "round 2, each reads its own: 9.00 GiB/s, wrong 3",
            "round 2, each reads the next one's: 0.50 GiB/s, wrong 3, the longest MiB took 0.10 s", "9000 MiB by 8 threads, WRONG 3"]

    def setUp(self):
        self.found = larger.phases(list(zip([190, 191, 240, 260, 261, 281, 282], self.SAID)), 100)

    def test_each_part_begins_as_the_one_before_it_ended(self):
        self.assertEqual([one.took for one in self.found], [90, 1, 49, 20, 1, 20])
        self.assertEqual([one.longest for one in self.found], [0.9, 0.01, 2.5, 0, 0, 0.1])
        self.assertEqual((self.found[2].wrong, self.found[3].round, self.found[3].speed), (3, 2, 0.4))

    def test_it_is_lost_while_it_is_filled_and_while_it_is_read_by_turns(self):
        draw = larger.random.Random(1)
        odd = [larger.moment(draw, number, self.found, 100) for number in range(1, 200, 2)]
        even = [larger.moment(draw, number, self.found, 100) for number in range(2, 200, 2)]
        self.assertTrue(all(9 <= at <= 81 for at in odd) and all(92 <= at <= 136 for at in even))

    def test_only_what_was_begun_after_the_loss_is_all_of_it_read_again(self):
        self.assertIs(larger.reads_all(self.found, 150), self.found[2])
        self.assertIs(larger.reads_all(self.found, 200), self.found[5])
        self.assertIsNone(larger.reads_all(self.found, 270))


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
        self.assertIn("9 losses: 9 cost nothing, 1 of them not in every way as they should be (1× it answered only after 4 s)", self.now())

    def test_a_home_that_dies_is_said_as_it_is(self):
        self.result("home", "cuts: 20; machines lost: 20; ran again by themselves: 19; ran again after s middle: 30; ran again after s most: 95; files confirmed: 5000; files missing: 1; files differ: 0")
        self.assertIn("20 machines gone, with every program in them. 19 started again by themselves", self.told.home())
        self.assertIn("Of 5,000 files they had confirmed to be on the disk 1 were missing", self.told.home())

    def test_the_curve_has_every_number_of_servers(self):
        self.result("curve", "servers: 3; on 2 times after the ramp: 1.90; on 2 percent: 95; on 3 times after the ramp: 2.80; on 3 percent: 93")
        self.assertIn("| Work done once spread | 1 | 1.90× | 2.80× |", self.told.curve())

    def test_how_fast_a_database_was_is_said_in_its_own_place(self):
        numbers = "servers lost: 3; right after a loss: 3; confirmed transactions: 70469; connections broken: 0; not a transaction for s most: {}; alone tps: 1613; without a loss tps: 507; with a loss tps middle: 406; clean: {}"
        text = "postgres (PostgreSQL) 17.12 (Debian)\n  1: worker-1 {} 10.4 s after it began"
        self.result("postgres", numbers.format(0, "yes"), text.format("reset"))
        self.readme("a <!--postgres--><!--/-->. b <!--postgres-speed--><!--/-->.")
        self.told.main()
        self.assertIn("was reset, 3 times: 3 times every transaction that a client saw confirmed was there, 70,469 in all", self.now())
        self.assertIn("found nothing wrong in any table, index or checksum<!--/-->. b", self.now())
        self.assertIn("b <!--postgres-speed-->507 transactions in a second, against 1,613 on one server<!--/-->.", self.now())
        # What is worse is said without being asked for.
        self.result("postgres", numbers.format(4, "NO"), text.format("without power"))
        self.assertIn("lost its power", self.told.postgres())
        self.assertIn("FOUND SOMETHING WRONG. Nothing was confirmed for 4 s at the longest", self.told.postgres())

    def test_what_is_slower_every_day_is_in_the_table(self):
        ms = {"exec": (20, 30, 40, 60000), "processes": (300, 500, 1000, 900), "file": (800, 200, 1300, 300), "lines": (9, 11, 50, 400)}
        self.result("daily", "; ".join(f"{thing} {loads} on {on} ms: {of[at]}" for thing, of in ms.items() for at, (loads, on) in enumerate(((0, "one"), (0, "all"), (8, "one"), (8, "all")))) + "; bound on one ms: 45; bound on all ms: 24104")
        table = self.told.daily()
        self.assertIn("| | One server | On all | One server, 8 programs compute | On all, 8 compute |", table)
        self.assertIn("| an `exec` | 20 ms | 30 ms | 40 ms | over a minute |\n", table)
        self.assertIn("| 400 lines of output | 9 ms | 11 ms | 50 ms | 400 ms |\n", table)
        self.assertIn("each bound to a processor | | | 45 ms | 24,104 ms |", table)

    def test_a_result_that_lacks_a_number_is_said_and_its_place_stays(self):
        self.result("daily", "exec 0 on one ms: 20; exec 0 on all ms: 30")
        self.readme("<!--daily-->as it was<!--/-->")
        with self.assertRaisesRegex(SystemExit, "daily: its result has no number named 'processes 0 on one ms'"):
            self.told.main()
        self.assertIn(">as it was<", self.now())

    PROGRAMS = """round 1, openssl, worker-0: 9.0 s
round 1, openssl, 8 at once: 9.5 s
round 1, openssl, all: 3.0 s
round 1, stockfish, worker-0: 45.0 s
round 1, stockfish, 8 at once: 50.0 s
round 1, stockfish, all: FAILED
round 1, redis, worker-0: 5.0 s
round 1, redis, 8 at once: 4.0 s
round 1, redis, all: 50.0 s

openssl           worker-0 9.0, 8 at once 9.5, all 3.0: 3.00 times, gains; expected: gains
redis             worker-0 5.0, 8 at once 4.0, all 50.0: 0.10 times, LOSES; expected: loses
stockfish         FAILED somewhere: see its rounds"""
    SCIENCE = "\n".join([*(f"round {round_}, {name}, {place}: {said}" for round_ in (1, 2, 3) for name, place, said in (
        ("smallpt", "worker-0", "40.0 s, made abc"), ("smallpt", "8 at once", "41.0 s, made abc"), ("smallpt", "all", "11.0 s, made abc"),
        ("xsbench", "worker-0", "20.0 s, made def"), ("xsbench", "8 at once", "21.0 s, made def"), ("xsbench", "all", "FAILED, made fed" if round_ == 2 else "19.0 s, made def"))),
        "round 2, xsbench, all: IT MADE fed AND NOT def", "", "smallpt           worker-0 40.0, 8 at once 41.0, all 11.0: 3.64 times, gains; expected: gains", "xsbench           FAILED somewhere: see its rounds"])

    def test_every_program_of_both_results_is_in_the_table_the_losers_and_the_failed_too(self):
        self.result("programs", "programs: 3; failed: 1; rounds: 1", self.PROGRAMS)
        self.result("programs-science", "programs: 2; failed: 1; rounds: 3", self.SCIENCE)
        self.result("programs-long", "programs: 0; failed: 0; rounds: 1", "")
        table = self.told.programs()
        self.assertIn("Of 5, 2 gain, 0 stay within 5%, 1 lose and 2 failed:", table)
        self.assertEqual([line.split(",")[0] for line in table.splitlines()[5:]], [f"| {name}" for name in ("smallpt", "openssl", "redis", "stockfish", "xsbench")])
        self.assertIn(" | 40 s | 41 s | 11 s | 3 | **3.64×** |", table)
        self.assertIn("| redis, a server and its clients | 5 s | 4 s | 50 s | 1 | 0.10× |", table)
        self.assertIn(" | 45 s | 50 s | failed 1 of 1 | 1 | **failed** |", table)
        self.assertIn(" | 20 s | 21 s | 19 s, made something else 1 of 3 | 3 | **failed** |", table)
        self.assertEqual((self.told.rounds(), self.told.without), ("once or three times, as the table says", []))

    def test_programs_without_the_second_result_are_said_and_that_it_is_missing_too(self):
        self.result("programs", "programs: 3; failed: 1; rounds: 1", self.PROGRAMS)
        (self.at / "programs").write_text('all="openssl:gains redis:loses\n    stockfish:loses smallpt:gains"\n')
        self.readme("<!--programs--><!--/-->")
        with self.assertRaises(SystemExit) as why:
            self.told.main()
        self.assertIn("there is no results/programs-science.txt", str(why.exception))
        self.assertIn("named before and in no result: smallpt", str(why.exception))
        self.assertIn("**3.00×**", self.now())

    def test_a_program_that_was_not_reached_has_a_row(self):
        rows = self.told.rows_of(self.PROGRAMS + "\nNOT REACHED in the 4 hours: gcc-jobs, xz")
        self.assertEqual([(row["name"], row["queue"], row["came"]) for row in rows[-2:]], [("gcc", True, "NOT REACHED"), ("xz", False, "NOT REACHED")])

    def test_what_physical_servers_did_stands_beside_it_and_only_if_it_was_measured(self):
        self.result("order", "turns: 5; forbidden: 0")
        self.readme("<!--order--><!--/-->")
        self.told.main()
        self.assertNotIn("physical", self.now())
        (self.at / "results/metal").mkdir()
        self.result("metal/order", "turns: 7000; forbidden: 0", "# 2000-01-01 00:00:00 UTC, on 3 servers")
        self.told.main()
        self.assertIn(">5 turns, 0 outcomes that x86 forbids. On 3 physical servers: 7,000 turns, 0 outcomes that x86 forbids<", self.now())
        self.assertEqual(self.told.under, "")


class Counted(unittest.TestCase):
    """What a script writes, with machines that are made up, is what `verify` counts and `told` says."""

    def setUp(self):
        self.verify, self.told = program("../../../verify"), program("told")
        self.root = Path(tempfile.mkdtemp())
        self.results = self.root / self.verify.HALVES / "results"
        self.results.mkdir(parents=True)
        self.told.HERE = self.results.parent
        self.addCleanup(shutil.rmtree, self.root)

    def said(self, name, does, given, every):
        with contextlib.redirect_stdout(None):
            say = servers.Result(self.results / f"{name}.txt")
            say("# 2000-01-01 00:00:00 UTC, on 4 servers")
            good = does(given, say, every)
        return good, self.results / f"{name}.txt"

    def wrong(self, does, path, *change):
        """What is found wrong in the result, once this was changed in it."""
        if change:
            was = path.read_text(encoding="utf-8")
            self.assertIn(change[0], was)
            path.write_text(was.replace(*change, 1), encoding="utf-8")
        checks = self.verify.Checks(self.root, loud=False)
        getattr(checks, does)(path)
        if change:
            path.write_text(was, encoding="utf-8")
        return checks.wrong

    def test_a_chain_is_what_going_through_its_steps_gives(self):
        for steps in (1, 7, goes_back.STEPS):
            x, lines = 3, []
            for line in range(1, 3):
                for _ in range(steps):
                    x = (x * 1103515245 + 12345) & 0x7FFFFFFF
                lines.append(f"{line} {x}")
            with mock.patch.object(goes_back, "STEPS", steps):
                self.assertEqual(goes_back.chain(3, 2), lines)

    def goes_back(self, boots=("a", "a", "a"), spoilt=0):
        every = [types.SimpleNamespace(name=f"worker-{at}", at=f"at-{at}", cpus=2, do=lambda *_: ("", 0)) for at in range(4)]
        number = iter(range(3))

        def machine(boot):
            does = lambda *words, **_: ("\n".join(goes_back.chain(int(words[1].rsplit(".")[-1]) + (spoilt and words[1].endswith(".2")), 30)), 0) if words[0] == "cat" else ("", 0)
            return types.SimpleNamespace(id="mch_1", processors=6, boot=lambda: boot, do=does, up=lambda _: None, lent=lambda: {"worker-2": [2, 3]}, state=lambda: {"on": "worker-3"}, __exit__=lambda *_: None)

        asked = lambda *words: {"members": [{"name": "worker-1", "health": "dead"}]} if words[0] == "node" else {"points": []}
        kept = lambda *_: types.SimpleNamespace(began=0.0, ready=lambda: True, went_on=lambda _: ({"now": "mch_2"}, time.time() - 20), ends=lambda: None)
        clock = types.SimpleNamespace(time=time.time, sleep=lambda _: None)
        with mock.patch.multiple(goes_back, STEPS=10, LINES=30, cut=lambda *_: time.time(), Machine=lambda *_, **__: machine("a"), Kept=kept, asked=asked, time=clock, looks=lambda *_: {"lenders": 1}, far=lambda _: [30] * 6, is_back=lambda *_: None,
                                 until=lambda _, what, *__, **___: what(), as_it_is=lambda *_: machine(boots[next(number)]),
                                 run=lambda words, *_, **__: ("\n".join(goes_back.chain(int(words[3]), 30)) if words[0] == "perl" else "", 0)):
            return self.said("goes-back", goes_back.goes_back, types.SimpleNamespace(memory="1G", each_s=60, times=3, after=None, cut=None, primes=False), every)

    def test_homes_that_are_gone_are_counted_from_their_lines(self):
        good, path = self.goes_back()
        self.assertTrue(good)
        self.assertEqual(self.wrong("goes_back", path), [])
        self.assertIn("3 homes gone for good, a point of the machine taken every 60 s: 3 went on from the last one on another server. They did 20.0 s of work again", self.told.goes_back())
        self.assertIn("0 of 540 lines", self.told.goes_back())
        self.assertRegex(self.told.keep(), r"^3 homes were taken away for good: every time the machine went on by itself on another server, .* and 0 of the lines they wrote were wrong$")
        for change, found in ((("with the same boot of its kernel", "WITH ANOTHER BOOT"), "went on from a point: 2 by its lines, and 3 by its sum"), (("lines, 0 of them wrong", "lines, 4 of them wrong"), "lines wrong: 4 by its lines, and 0 by its sum"),
                              (("answered on worker-3", "answered on worker-1"), "which is gone"), (("homes lost: 3", "homes lost: 4"), "homes lost: 3 by its lines, and 4 by its sum"), (("asked for 20.0 s", "asked for 99.0 s"), "went back s most: 99.0"),
                              (("\n  2: ", "\n  4: "), "not numbered")):
            with self.subTest(found):
                self.assertTrue(any(found in one for one in self.wrong("goes_back", path, *change)))

    def test_a_home_after_which_not_all_went_on_is_said(self):
        good, path = self.goes_back(boots=("a", "b", "a"), spoilt=1)
        self.assertFalse(good)
        self.assertEqual(self.wrong("goes_back", path), [])
        self.assertIn("3 homes gone for good, a point of the machine taken every 60 s: 2 went on", self.told.goes_back())
        self.assertIn("2 times the machine went on by itself", self.told.keep())
        self.assertRegex(self.told.goes_back(), r"[1-9]\d* of 540 lines that their programs wrote were wrong")

    def held(self, answers=40, ended=None, lost=0, spoilt=0):
        """Two homes that are lost; of the second one client hears `answers`, and `lost` of them are in no file."""
        every = [types.SimpleNamespace(name=f"worker-{at}", at=f"at-{at}", cpus=2, do=lambda *_: ("", 0)) for at in range(4)]
        now, number, gone_at = [1000.0], [0], [0.0]

        def passes(seconds=0.0):
            now[0] += seconds
            return now[0]

        def cut(*_):
            gone_at[0] = passes(1)
            return gone_at[0]

        def heard(name):
            last = number[0] == 2 and name == 1
            many = answers if last else 40
            return {"name": name, "answers": many, "wrong": 0, "longest": 9.5 if many else 0.0, "ended": ended if last else None, "took": [0.5, 9.5, *[0.01] * (many - 2)] if many else [], "at": [gone_at[0] - 0.005, *[gone_at[0] + 9] * (many - 1)] if many else []}

        def file(name):
            if name.startswith("/var/tmp/chain."):
                return "\n".join(goes_back.chain(int(name.rsplit(".")[-1]) + (spoilt and name.endswith(".2")), 20))
            one = heard(int(name.rsplit(".")[-1]))
            return "\n".join(f"{n:08d}" for n in range(1, one["answers"] + 1 - (lost if one["name"] == 1 and number[0] == 2 else 0)))

        class Made:
            id, processors = "mch_1", 4

            def __init__(self, processors=4, *_, **__):
                self.processors = processors

            def do(self, *words, **_):
                return (file(words[1]), 0) if words[0] == "cat" else ("", 0)

            def start(self, *_):
                return types.SimpleNamespace(communicate=lambda **_: (json.dumps([heard(name) for name in range(held.CONNECTIONS)]), ""))

            boot, address, up = lambda _: "a", lambda _: "10.64.0.14", lambda *_: None
            state, __exit__ = lambda _: {"on": "worker-3"}, lambda *_: None

        def kept(*_, **__):
            number[0] += 1
            return types.SimpleNamespace(began=0.0, ready=lambda: True, went_on=lambda _: ({"now": "mch_2"}, passes(6.0) - 8), ends=lambda: None)

        clock = types.SimpleNamespace(time=lambda: passes(0.01), sleep=passes)
        with mock.patch.multiple(goes_back, STEPS=10), mock.patch.multiple(held, STEPS=10, LINES=20, Machine=Made, Holds=kept, asked=lambda *_: {"points": []}, time=clock, looks=lambda *_: {"lenders": 1, "away": [2, 3]}, far=lambda _: [20] * 4,
                                                                           is_back=lambda *_: None, until=lambda _, what, *__, **___: what(), as_it_is=lambda *_: Made(), run=lambda *_, **__: ("", 0), cut=cut, named=lambda *_: "dsk_1"):
            return self.said("held", held.held, types.SimpleNamespace(memory="1G", each_s=5, times=2, after=None, cut=None), every)

    def test_homes_lost_with_connections_open_are_counted_from_their_lines(self):
        good, path = self.held()
        self.assertTrue(good)
        self.assertEqual(self.wrong("held", path), [])
        self.assertIn("2 homes were taken away for good with 8 connections open to the machine: all of them went on. Of 320 answers 0 were wrong, and 0 writes that a client saw confirmed were missing.", self.told.held())
        self.assertIn("an answer took 500.0 ms at the middle, 0.0 without that, and 19 of 20 came within 500.0 ms, and the machine was on several servers 100% of the time", self.told.held())
        self.assertIn("8 of 8 connections went on, 0 answers wrong", self.told.held_in_short())
        for change in (("4 connections went on: ", "3 connections went on (ENDED: it was closed): "), ("number missing: 0", "number missing: 1"), ("homes lost: 2", "homes lost: 3"), ("the same address", "ANOTHER ADDRESS")):
            with self.subTest(change):
                self.assertTrue(self.wrong("held", path, *change))

    def test_a_connection_that_ended_or_was_never_answered_does_not_pass(self):
        for what in ({"answers": 0, "ended": "timed out"}, {"ended": "it was closed"}, {"lost": 1}, {"spoilt": 1}):
            with self.subTest(what):
                good, path = self.held(**what)
                self.assertFalse(good)
                if "spoilt" not in what and "lost" not in what:
                    self.assertIn("7 of them went on", self.told.held())

    def known(self, says=known.RIGHT, boots=("a",)):
        every = [types.SimpleNamespace(name=f"worker-{at}", at=f"at-{at}", cpus=2, do=lambda *_: ("", 0)) for at in range(4)]
        took, boots = iter(range(99)), iter([*boots, *"a" * 99])

        def machine(processors, *_, **__):
            begun = lambda _, below, *__: types.SimpleNamespace(poll=lambda: None, communicate=lambda **_: (f"{says if below == str(known.BELOW) else known.RIGHT + 37}\n", None))
            return types.SimpleNamespace(id="mch_1", processors=processors, start=begun, boot=lambda: next(boots), do=lambda *words, **_: (f"{processors}\n" if words[0] == "nproc" else "primesieve 12.7\n", 0), spread=lambda _: None,
                                         lent=lambda: {f"worker-{at}": [2 * at, 2 * at + 1] for at in (1, 2, 3)}, __exit__=lambda *_: None)

        clock = types.SimpleNamespace(time=lambda: 10.0 * next(took), sleep=lambda _: None)
        with mock.patch.multiple(known, Machine=machine, named=lambda *_: "d", vx=lambda *_: "", run=lambda *_: ("", 0), is_back=lambda *_: None, looks=lambda *_: {"lenders": 3, "away": [2, 3, 4, 5]}, time=clock):
            return self.said("known", known.known, types.SimpleNamespace(memory="2G", times=2, after=None, cut=None), every)

    def test_a_number_that_is_known_is_held_against_what_each_count_says(self):
        good, path = self.known()
        self.assertTrue(good)
        self.assertEqual(self.wrong("known", path), [])
        self.assertIn("while a server that it ran on was reset, 2 times: 2 times it said 37,607,912,018", self.told.known())
        for change, found in ((("37,607,912,018, with", "37,607,912,019, with"), "37,607,912,019 is said to be right"), (("servers lost: 2", "servers lost: 3"), "servers lost: 2 by its lines, and 3 by its sum"), (("processors [2, 3] ran", "processors [2] ran"), "processors that ran there: 3"),
                              (("2, a loss: 37,607,912,018", "2, a loss: NO NUMBER"), "did not come to a number")):
            with self.subTest(found):
                self.assertTrue(any(found in one for one in self.wrong("known", path, *change)), self.wrong("known", path, *change))

    def postgres(self, loses=0, breaks="", checks="amcheck 0\nChecksum operation completed\nBad checksums:  0"):
        every = [types.SimpleNamespace(name=f"worker-{at}", at=f"at-{at}", cpus=2, do=lambda *_: ("", 0)) for at in range(3)]
        there = {"rows": 0}

        def does(*words, **_):
            if words[0] == "hostname":
                return "10.0.0.2 \n", 0
            asked = words[3] if len(words) > 3 else ""
            if words[2] == postgres.RAN_ON:
                return "2\n3\n4\n5\n", 0
            if words[2] == postgres.ENDS:
                return checks, 0
            if "postmaster" in asked:
                return "2000-01-01", 0
            return (f"{there['rows'] - (asked == postgres.CONTROL)}|5|5|5|5" if asked else "postgres (PostgreSQL) 17.12", 0)

        def machine(processors, *_, **__):
            there["rows"] = 0
            return types.SimpleNamespace(id="mch_1", processors=processors, boot=lambda: "a", spread=lambda _: None, lent=lambda: {"worker-1": [2, 3], "worker-2": [4, 5]}, do=does, __exit__=lambda *_: None)

        def begins(_):
            there["rows"] += 700 - loses
            said = f"progress: 1.0 s, 20.0 tps\nprogress: 2.0 s, 0.0 tps\nprogress: 3.0 s, 0.0 tps\n{breaks}\nnumber of transactions actually processed: 700\nnumber of failed transactions: 0 (0.000%)\ntps = 17.5 (without)\n"
            return types.SimpleNamespace(poll=lambda: None, communicate=lambda **_: (said, None))

        clock = types.SimpleNamespace(time=lambda: 10.0, sleep=lambda _: None)
        with mock.patch.multiple(postgres, Machine=machine, Client=lambda _: types.SimpleNamespace(begins=begins), named=lambda *_: "d", run=lambda *_: ("", 0), cut=lambda *_: 0.0, is_back=lambda *_: None, looks=lambda *_: {"lenders": 2}, time=clock):
            return self.said("postgres", postgres.postgres, types.SimpleNamespace(memory="4G", times=2, after=None, cut=None), every)

    def test_what_a_client_saw_confirmed_has_to_be_in_the_database(self):
        good, path = self.postgres()
        self.assertTrue(good)
        self.assertEqual(self.wrong("postgres", path), [])
        self.assertIn("2 times every transaction that a client saw confirmed was there, 2,100 in all, every sum was right and 0 connections broke", self.told.postgres())
        self.assertIn("Nothing was confirmed for 2 s at the longest", self.told.postgres())
        for change, found in ((("1,400 rows of 1,400", "1,399 rows of 1,400"), "are said to be as many"), (("2,100 rows of 2,100", "2,099 rows of 2,099"), "where 2,100 transactions were confirmed"), (("servers lost: 2", "servers lost: 3"), "servers lost: 2 by its lines"), (("with 2 of its 4 processes", "with 3 of its 4 processes"), "processes that ran there: 5 by its lines"),
                              (("  2: worker-2", "  4: worker-2"), "not numbered"), (("  1: worker-1", "  1: NO END, worker-1"), "did not come to its end")):
            with self.subTest(found):
                self.assertTrue(any(found in one for one in self.wrong("postgres", path, *change)), self.wrong("postgres", path, *change))

    def test_a_database_that_lost_something_is_a_failure(self):
        for how in ({"loses": 1}, {"breaks": "pgbench: error: client 3 aborted in command 5"}, {"checks": "amcheck 2\nBad checksums:  0"}, {"checks": "amcheck 0\nBad checksums:  1"}):
            with self.subTest(how):
                good, path = self.postgres(**how)
                self.assertFalse(good)
                self.assertEqual(self.wrong("postgres", path), [])

    def test_a_number_that_came_out_wrong_is_a_failure(self):
        for how in ({"says": known.RIGHT - 1}, {"boots": ("a",) * 5 + ("b",)}):
            with self.subTest(how):
                good, path = self.known(**how)
                self.assertFalse(good)
                self.assertEqual(self.wrong("known", path), [])

    def beside(self, again=False):
        every = [types.SimpleNamespace(name=f"worker-{at}", cpus=2, do=lambda *_: ("", 0)) for at in range(4)]
        boots = iter(range(99))

        class Two:
            processors = 8
            spread = lambda self, _: None
            lent = lambda self: {"worker-0": [], "worker-1": [], "worker-2": []}
            boot = lambda self: next(boots) if again else "a"
            do = lambda self, *words, **_: ("\n".join(goes_back.chain(int(words[1].rsplit(".")[-1]), 2000)), 0) if words[0] == "cat" else ("", 0)
            __enter__ = lambda self: self
            __exit__ = lambda self, *_: None

        paces = iter([400.4, 210.4, 205.4, 410.0, 199.0, 220.0, 390.0, 200.0, 201.0])
        with mock.patch.multiple(beside, STEPS=10, Machine=lambda *_, **__: Two(), a_second=lambda *_: next(paces), far=lambda _: [2000], is_back=lambda *_: None, until=lambda _, what, *__: what(),
                                 time=types.SimpleNamespace(time=time.time, sleep=lambda _: None)), mock.patch.object(goes_back, "STEPS", 10):
            return self.said("beside", beside.beside, types.SimpleNamespace(memory="1G", times=3, after=None), every)

    def test_two_machines_side_by_side_are_counted_from_their_lines(self):
        good, path = self.beside()
        self.assertTrue(good)
        self.assertEqual(self.wrong("besides", path), [])
        self.assertEqual(self.told.beside(), "together they did 1.04 times the work of one by itself. A server that lent to both was reset, 3 times over: neither machine started again, and 0 of 96,000 lines that their programs wrote were wrong")
        for change, found in ((("lines 0 are wrong", "lines 1 are wrong"), "lines wrong: 1 by its lines, and 0 by its sum"), (("neither started again", "ONE STARTED AGAIN"), "started again: 1 by its lines"), (("two together: 416", "two together: 476"), "two together"),
                              (("side by side 210", "side by side 310"), "are not 1.04 times 400"), (("rounds: 3", "rounds: 5"), "rounds: 3 by its lines")):
            with self.subTest(found):
                self.assertTrue(any(found in one for one in self.wrong("besides", path, *change)))

    def test_a_machine_that_started_again_beside_another_is_said(self):
        good, path = self.beside(again=True)
        self.assertFalse(good)
        self.assertEqual(self.wrong("besides", path), [])
        self.assertIn("in 3 of them a machine started again", self.told.beside())

    def test_programs_that_failed_are_counted_and_none_is_left_out(self):
        path = self.results / "programs-science.txt"
        path.write_text(Told.SCIENCE + "\nIn numbers: programs: 2; gain: 1; the same: 0; lose: 0; failed: 1; rounds: 3\n", encoding="utf-8")
        self.assertEqual(self.wrong("programs", path), [])
        for change, found in ((("smallpt, all: 11.0", "smallpt, all: 911.0"), ""), (("xsbench           FAILED somewhere: see its rounds\n", ""), "xsbench: failed by its rounds or by its table"), (("failed: 1", "failed: 0"), "failed: 1 by its lines, and 0 by its sum"),
                              (("times, gains", "times, LOSES"), "is said to be: LOSES")):
            with self.subTest(change):
                wrong = self.wrong("programs", path, *change)
                self.assertTrue(any(found in one for one in wrong) or (not found and not wrong), wrong)

    def test_a_result_older_than_the_vmm_it_names_is_none(self):
        (self.results / "one.txt").write_text("# 2026-01-02 03:04:05 UTC, on 4 servers\n# worker/vmm is the git tree abc\n", encoding="utf-8")
        made = 1767323045
        for first, bad in ((made, 0), (made + 1, 1), (None, 0)):
            with mock.patch.multiple(self.verify, git=lambda *_: "abc", since=lambda _, first=first: first):
                checks = self.verify.Checks(self.root, loud=False)
                checks.builds()
            self.assertEqual(sum("was begun 2026-01-02 03:04:05" in one for one in checks.wrong), bad)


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
