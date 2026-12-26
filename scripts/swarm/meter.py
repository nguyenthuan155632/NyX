"""What a NyX and its browsers take of this Mac, and how soon it answers.

    python3 scripts/swarm/meter.py APP SOCKET FILE       until its input ends
    python3 scripts/swarm/meter.py APP SOCKET FILE on    until it is stopped

APP is the process of a NyX that answers for itself (see lab.sh), and SOCKET its
socket. FILE gets a line of JSON ten times a second, with `at` in seconds of the
clock:

- `kinds`: for each kind of process how many there are, their memory in bytes (the
  footprint, as Activity Monitor has it) and their processor time in seconds since
  the start, with what those took that are gone. `nyx` is NyX itself; `pages`, `gpu`
  and `network` are WebKit's or Chrome's; `browser` is Chrome's first process, and
  `other` what else Chrome has.
- `busy`: processor seconds of the whole Mac so far, whoever used them.
- `answers`: how long NyX took to answer `tabs`, in ms, asked every 50 ms at its
  socket. Its event loop answers that, which also takes what is typed and draws.

Whose a process is: macOS says for WebKit's which program they work for, and Chrome's
are the children of NyX and theirs. So nothing of another NyX or Chrome is counted.
"""
import ctypes
import json
import os
import socket
import statistics
import sys
import threading
import time

EACH, ASKED_EACH = 0.1, 0.05
system = ctypes.CDLL(None)


class Usage(ctypes.Structure):
    """`rusage_info_v2`: all of it are numbers of 64 bits after the first 16 bytes."""

    _fields_ = [("uuid", ctypes.c_uint8 * 16)] + [
        (name, ctypes.c_uint64)
        for name in "user system idle_wakes wakes pageins wired resident footprint began ended child_user child_system child_idle child_wakes child_pageins child_elapsed read written".split()
    ]


class Short(ctypes.Structure):
    """`proc_bsdshortinfo`"""

    _fields_ = [("pid", ctypes.c_uint32), ("parent", ctypes.c_uint32), ("group", ctypes.c_uint32), ("status", ctypes.c_uint32), ("name", ctypes.c_char * 16)] + [
        (name, ctypes.c_uint32) for name in "flags uid gid ruid rgid svuid svgid more".split()
    ]


class Base(ctypes.Structure):
    _fields_ = [("numer", ctypes.c_uint32), ("denom", ctypes.c_uint32)]


base = Base()
system.mach_timebase_info(ctypes.byref(base))
TICK = base.numer / base.denom / 1e9


def used(pid):
    """Processor seconds and bytes of a process; None when it is gone."""
    of = Usage()
    if system.proc_pid_rusage(pid, 2, ctypes.byref(of)) != 0:
        return None
    return (of.user + of.system) * TICK, of.footprint


def all_pids():
    room = (ctypes.c_int * 8192)()
    n = system.proc_listallpids(room, ctypes.sizeof(room))
    return set(room[:n]) - {0}


def parent(pid):
    of = Short()
    return of.parent if system.proc_pidinfo(pid, 13, ctypes.c_uint64(0), ctypes.byref(of), ctypes.sizeof(of)) > 0 else 0


def path(pid):
    room = ctypes.create_string_buffer(4096)
    return os.fsdecode(room.value) if system.proc_pidpath(pid, room, 4096) > 0 else ""


def words(pid):
    """The command line, of which only the kind of a helper of Chrome is looked at."""
    size, room = ctypes.c_size_t(1 << 18), ctypes.create_string_buffer(1 << 18)
    what = (ctypes.c_int * 3)(1, 49, pid)
    return room.raw[: size.value] if system.sysctl(what, 3, room, ctypes.byref(size), None, 0) == 0 else b""


class Family:
    """The processes of one NyX. Each new one is looked at once."""

    def __init__(self, app):
        self.app, self.kinds, self.known = app, {app: "nyx"}, {app}

    def look(self):
        """{pid: kind} of those that are there now."""
        there = all_pids()
        self.known &= there
        for pid in [pid for pid in self.kinds if pid not in there]:
            del self.kinds[pid]
        for pid in sorted(there - self.known):
            kind = self.kind(pid)
            # A process that has not become its program yet is looked at again.
            if kind is not None:
                self.known.add(pid)
            if kind:
                self.kinds[pid] = kind
        return dict(self.kinds)

    def kind(self, pid):
        at = path(pid)
        if "com.apple.WebKit." in at:
            if system.responsibility_get_pid_responsible_for_pid(pid) != self.app:
                return ""
            return next((kind for end, kind in [("WebContent", "pages"), ("GPU", "gpu"), ("Networking", "network")] if end in at), "other")
        if "Google Chrome" not in at:
            return "" if at and not at.endswith("/nyx") else None
        up = parent(pid)
        if up == self.app:
            return "browser"
        if up not in self.kinds:
            return ""
        said = words(pid)
        return next((kind for flag, kind in [(b"--type=renderer", "pages"), (b"--type=gpu-process", "gpu"), (b"network.mojom.NetworkService", "network")] if flag in said), "other")

    def pages(self):
        """How many processes draw pages."""
        return sum(kind == "pages" for kind in self.look().values())


def busy():
    """Processor seconds that all of this Mac has used so far."""
    ticks, n = (ctypes.c_uint32 * 4)(), ctypes.c_uint32(4)
    system.host_statistics(system.mach_host_self(), 3, ticks, ctypes.byref(n))
    user, kernel, _, nice = ticks
    return (user + kernel + nice) / os.sysconf("SC_CLK_TCK")


def ask(at):
    """How many ms NyX takes to list its tabs."""
    began = time.perf_counter()
    with socket.socket(socket.AF_UNIX) as s:
        s.settimeout(10)
        s.connect(at)
        s.sendall(b"nyx 1 tabs\n")
        s.shutdown(socket.SHUT_WR)
        while s.recv(65536):
            pass
    return (time.perf_counter() - began) * 1000


class Meter:
    def __init__(self, app, at):
        self.family, self.at, self.answers, self.stop = Family(app), at, [], threading.Event()
        # Of each process what it took so far, and of those that are gone in all.
        self.last, self.gone, self.first = {}, {}, {}

    def asks(self):
        while not self.stop.wait(ASKED_EACH):
            try:
                took = round(ask(self.at), 2)
            except OSError:
                took = None
            # Only now: a sample takes the list away, also while NyX has not answered.
            self.answers.append(took)

    def sample(self):
        kinds, seen = {}, {}
        for pid, kind in self.family.look().items():
            of = used(pid)
            if of is None:
                continue
            # What it had taken before this began is not counted.
            took = of[0] - self.first.setdefault(pid, of[0] if not self.last and not self.gone else 0)
            seen[pid] = (kind, took)
            row = kinds.setdefault(kind, [0, 0, 0])
            row[0] += 1
            row[1] += of[1]
            row[2] += took
        for pid, (kind, took) in self.last.items():
            if pid not in seen:
                self.gone[kind] = self.gone.get(kind, 0) + took
        self.last = seen
        for kind, took in self.gone.items():
            kinds.setdefault(kind, [0, 0, 0])[2] += took
        answers, self.answers = self.answers, []
        return {"at": round(time.time(), 3), "busy": round(busy(), 2), "kinds": {kind: [n, memory, round(took, 3)] for kind, (n, memory, took) in kinds.items()}, "answers": answers}

    def run(self, file, on):
        threading.Thread(target=self.asks, daemon=True).start()
        if not on:
            threading.Thread(target=lambda: (sys.stdin.read(), self.stop.set()), daemon=True).start()
        with open(file, "w", encoding="utf-8") as out:
            due = time.monotonic()
            while not self.stop.is_set():
                out.write(json.dumps(self.sample()) + "\n")
                out.flush()
                due = max(due + EACH, time.monotonic())
                self.stop.wait(due - time.monotonic())
            mine = os.times()
            out.write(json.dumps({"meter": round(mine.user + mine.system, 2)}) + "\n")


def percentile(all, part):
    all = sorted(all)
    return round(all[min(len(all) - 1, int(len(all) * part))], 2) if all else None


def spread(all):
    return {"n": len(all), "median": round(statistics.median(all), 2), "p95": percentile(all, 0.95), "most": round(max(all), 2)} if all else None


def told(all, began, ended, seconds, clients=0):
    """What the samples `all` say of the time from `began` to `ended`: `seconds` of it were
    work, and `clients` are the processor seconds of what drove the pages."""
    inside = [s for s in all if began <= s["at"] <= ended]
    first = max((s for s in all if s["at"] < began), key=lambda s: s["at"])
    last = min((s for s in all if s["at"] >= ended), key=lambda s: s["at"], default=inside[-1])
    cpu = lambda s: {kind: of[2] for kind, of in s["kinds"].items()}
    took = {kind: round(s - cpu(first).get(kind, 0), 2) for kind, s in cpu(last).items()}
    memory = lambda s: sum(of[1] for of in s["kinds"].values())
    top = max(inside, key=memory)
    # Over about a second, as a sample alone says little.
    cores = [(sum(cpu(b).values()) - sum(cpu(a).values())) / (b["at"] - a["at"]) for a, b in zip(inside, inside[10:])]
    pages = [s["kinds"]["pages"] for s in inside if s["kinds"].get("pages", [0])[0]]
    return {
        "cpu_s": took, "cores": round(sum(took.values()) / seconds, 2), "cores_most": round(max(cores, default=0), 2),
        "others_cores": round((last["busy"] - first["busy"] - sum(took.values()) - clients) / (last["at"] - first["at"]), 2),
        "memory_mb": round(memory(top) / 1e6), "memory_before_mb": round(memory(first) / 1e6),
        "memory_of": {kind: [n, round(bytes / 1e6)] for kind, (n, bytes, _) in top["kinds"].items()},
        "page_process_mb": round(statistics.median(bytes / n for n, bytes, _ in pages) / 1e6) if pages else None,
        "answers": spread([ms for s in inside for ms in s["answers"] if ms is not None]),
        "unanswered": sum(ms is None for s in inside for ms in s["answers"]),
    }


if __name__ == "__main__":
    Meter(int(sys.argv[1]), sys.argv[2]).run(sys.argv[3], len(sys.argv) > 4)
