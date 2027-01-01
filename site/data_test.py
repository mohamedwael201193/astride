#!/usr/bin/env python3
"""What data.py reads of the count and of the database, on files that are not there yet: python3 site/data_test.py"""

import sys
import tempfile
import unittest
from importlib.machinery import SourceFileLoader
from pathlib import Path

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
data = SourceFileLoader("data", str(HERE / "data.py")).load_module()

HEAD = """# 2026-12-31 08:00:00 UTC, on 4 servers
# worker-0, the home: 2 processors of an AMD EPYC 9B45, 7.7 GiB, Linux 7.0.0-1022-gcp, AVIC N, load before 0.17
# worker/vmm is the git tree 9dbd8a9c; virtax-vmm has the sha256 6c84
"""
KNOWN = HEAD + """
primesieve 12.7, <https://github.com/kimwalisch/primesieve>
worker-0 alone, 2 processors:
  alone: 37,607,912,018: right, 115.2 s, the same boot, nproc says 2

One machine of 8 processors on 4 servers, without a loss and then with one, 2 times:
  1, no loss: 37,607,912,018: right, 38.8 s, the same boot, nproc says 8
  1, a loss: 37,607,912,018, with worker-2 reset 14.1 s after it began, on which its processors [4, 5] ran (lenders 3, then 2): right, 52.0 s, the same boot, nproc says 8
  2, no loss: 37,607,912,018: right, 38.6 s, the same boot, nproc says 8
  2, a loss: 37,607,912,018, with worker-1 reset 9.0 s after it began, on which its processors [2, 3] ran (lenders 3, then 2): right, 55.0 s, the same boot, nproc says 8
In numbers: servers lost: 2; processors that ran there: 4; right after a loss: 2; right without: 2; alone s: 115.2; without a loss s middle: 38.7; with a loss s middle: 53.5; with a loss s most: 55.0; control: found; servers: 4
"""
LINE = "  {0}: {1}: {2} transactions confirmed, 400 in a second, none for {3} s at the longest; {4} rows of {5}, all sums are one, {6} connections broken, 0 failed, the same start of the database\n"
END = "In numbers: servers lost: 1; right after a loss: {0}; confirmed transactions: 3000; connections broken: {1}; not a transaction for s most: 2; alone tps: 600; without a loss tps: 500; with a loss tps middle: 400; clean: yes; control: {2}; servers: 4\n"

ROUND = "  {0}: worker-1 is gone for good, with 2 of the machine's 4 processors at other servers, as 62% of the time before, and 4 connections open. 6.3 s after, the machine answered on worker-2, with the same boot of its kernel and the same address. The first client had its next answer after 0.30 s, and every one after 0.47 s. {1}: {2} answers, 0 wrong, the longest after 2.1 s, and before the loss one at the middle after 50.6 ms, 19 of 20 within 133.4 ms, where it took 5.6 ms with nobody to keep the machine; files with a confirmed number missing: 0. Of 1600 lines computed 0 wrong.\n"
HELD = "In numbers: homes lost: 2; went on: 2; connections open: 8; connections went on: {0}; answers: {1}; answers wrong: 0; confirmed missing: 0; lines wrong: 0; a point every s: 2; an answer after ms middle: 50.6; not kept an answer after ms: 5.6; an answer after ms 19 of 20: 133.4; first heard again after s middle: 0.30; all heard again after s middle: 0.47; all heard again after s most: 0.47; ran again after s middle: 0.7; waited s middle: 2.1; waited s most: 2.1; processors away: 4; spread percent middle: 62; servers: 4\n"


class Read(unittest.TestCase):
    def of(self, name, text, read):
        with tempfile.TemporaryDirectory() as there:
            (Path(there) / f"{name}.txt").write_text(text, encoding="utf-8")
            was, data.RESULTS = data.RESULTS, Path(there)
            try:
                return read()
            finally:
                data.RESULTS = was

    def database(self, right=1, broken=0, control="found", there="3,000"):
        bad = "" if there == "3,000" else " NOT AS MANY"
        text = HEAD + "home: sixteen connections that\npostgres (PostgreSQL) 17.12 (Debian)\n" + LINE.format("alone", "no loss", "500", 0, "500", "500", 0) + LINE.format("before", "no loss", "1,000", 0, "1,000", "1,000", 0)
        text += LINE.format("1", "worker-3 without power 10.3 s after it began (lenders 3, then 2)", "2,000", 2, there, "3,000" + bad, broken)
        return self.of("postgres", text + END.format(right, broken, control), data.database)

    def held(self, went="4 connections went on", many=8, answers=7474):
        return self.of("held", HEAD + ROUND.format(1, "4 connections went on", 3737) + ROUND.format(2, went, 3737) + HELD.format(many, answers), data.held)

    def test_homes_that_died_with_connections_open(self):
        found = self.held()
        self.assertEqual((found["open"], found["went"], found["answers"], found["missing"], found["after"], found["every"], found["each"], found["alone"]), (8, 8, 7474, 0, 0.47, 2, 50.6, 5.6))
        self.assertEqual([one["on"] for one in found["rounds"]], ["worker-2", "worker-2"])
        self.assertEqual(found["rounds"][0]["away"], 2)

    def test_homes_of_which_a_connection_ended(self):
        found = self.held("3 connections went on (ENDED: it was closed)", 7)
        self.assertEqual((found["open"], found["went"], found["rounds"][1]["went"]), (8, 7, 3))

    def test_homes_whose_end_says_other_than_their_lines(self):
        self.assertIsNone(self.held(many=7))
        self.assertIsNone(self.held(answers=9000))

    def test_a_count_on_four_servers(self):
        found = self.of("known", KNOWN, data.known)
        self.assertEqual((found["alone"], found["each"], found["losses"], found["right"]), (115.2, 2, 2, 2))
        # Of two in the middle the slower one.
        self.assertEqual((found["without"]["seconds"], found["with"]["seconds"]), (38.8, 55.0))
        self.assertEqual(found["with"]["lost"], {"server": "worker-1", "how": "reset", "at": 9.0, "ran": [2, 3]})

    def test_a_count_whose_end_says_other_than_its_lines(self):
        self.assertIsNone(self.of("known", KNOWN.replace("servers lost: 2", "servers lost: 3"), data.known))
        self.assertIsNone(self.of("known", KNOWN.replace("control: found", "control: NOT FOUND"), data.known))

    def test_nothing_is_there(self):
        self.assertIsNone(self.of("other", "", data.known))
        self.assertIsNone(self.of("other", "", data.database))

    def test_a_database_without_power(self):
        found = self.database()
        self.assertEqual(found["steps"][1]["lost"], {"server": "worker-3", "how": "power", "at": 10.3})
        self.assertEqual((found["clients"], found["version"], found["still"], len(found["steps"])), ("sixteen", "17.12", 2, 2))
        self.assertTrue(all(step["good"] for step in found["steps"]))

    def test_what_went_wrong_is_said(self):
        found = self.database(right=0, there="2,999")
        self.assertFalse(found["steps"][1]["good"])
        self.assertEqual(found["right"], 0)
        self.assertEqual(self.database(right=0, broken=1)["broken"], 1)
        # One that the last line calls right and the lines do not is not shown at all.
        self.assertIsNone(self.database(right=1, there="2,999"))
        self.assertIsNone(self.database(control="NOT FOUND"))


if __name__ == "__main__":
    unittest.main()
