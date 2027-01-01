"""measure jail: what somebody who has taken over a vmm could do to its server, to the machine beside it and to the cluster.

Each of these things is tried twice on this server, by `worker/vmm/tests/jail.rs`: as root, as every vmm ran before, where it has
to work, and by a process in the very jail that each vmm here enters before it has a second thread. Beside it runs a machine whose
disk is one of the things that are tried for, and which has to run on untouched. An attack that fails in both
proves nothing, and counts as a fault of this drill."""

import os
import re

from servers import Machine, Stops, run

ATTACK = re.compile(r"^(.{52}) (yes|no: .*?) +(yes|no: .*)$")


def jail(given, say, every):
    say(__doc__.split("\n\n", 1)[1].strip())
    drill = os.environ.get("DRILL")
    if not drill:
        raise Stops("DRILL is the program that `cargo test -p virtax-vmm --test jail --no-run` builds")
    with Machine(1, "512M", on=every[0], name="neighbour", spreads=False) as machine:
        machine.do("sh", "-c", "setsid sh -c 'n=0; while :; do n=$((n + 1)); echo $n > /var/tmp/beats; sleep 0.1; done' > /dev/null 2>&1 < /dev/null &")
        boot, beats = machine.boot(), lambda: int(machine.do("cat", "/var/tmp/beats")[0].strip() or 0)
        before = beats()
        vmms = run(["sudo", "sh", "-c", "for p in $(pgrep -x virtax-vmm); do echo $(awk '/^Uid/ {print $2}' /proc/$p/status) $(awk '/^CapEff/ {print $2}' /proc/$p/status) $(awk '/^Seccomp:/ {print $2}' /proc/$p/status); done"])[0].split("\n")
        vmms = [one.split() for one in vmms if one.strip()]
        out, code = run(["sudo", f"NEIGHBOUR_VOLUME={machine.disk}", drill, "--ignored"], 180)
        after = beats()
        runs = machine.boot() == boot and after > before
    found = [found.groups() for line in out.splitlines() if (found := ATTACK.match(line))]
    as_root, jailed = sum(one[1] == "yes" for one in found), sum(one[2] == "yes" for one in found)
    say("")
    for what, root, inside in found:
        say(f"  {what.strip()}: as root {'it works' if root == 'yes' else root}; in the jail {'IT WORKS' if inside == 'yes' else inside}")
    rootless = sum(one[0] != "0" and one[1].strip("0") in ("", "4") and one[2] == "2" for one in vmms)
    say(f"\nthe vmms that ran on this server meanwhile: {len(vmms)}, of which {rootless} are users of their own with at most the right to read, and a list of calls that are refused")
    say(f"the machine beside it {'runs on' if runs else 'DOES NOT RUN ON'}: it counted from {before} to {after}")
    say.ends(attacks=len(found), work_as_root=as_root, work_in_the_jail=jailed, vmms=len(vmms), vmms_in_their_jail=rootless, neighbour="runs on" if runs else "DOES NOT")
    return code == 0 and len(found) >= 28 and as_root == len(found) and jailed == 0 and runs and rootless == len(vmms) > 0
