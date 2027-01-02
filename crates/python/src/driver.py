# Runs inside the interpreter (MicroPython or CPython), talking to Pr1sme over stdin/stdout.
# A request is lines "L<source line>" ending with "E"; "N" asks for the version, "M" for the names
# the session can use (see _names). Each reply is
# the program's own output followed by a line holding MARK, then "ok" or the error.
# While a program runs, the prisme module asks Pr1sme things: a line ending with CALL, the
# request, its argument; the answer comes back on stdin as "ok <text>" or "error <message>".
import sys
import builtins

MARK = "\x00\x01prisme\x01\x00"
CALL = "\x00\x01prisme?\x01\x00"

# Files: scripts use the apps' paths. PRISME_HOME is the disk folder that is the apps'
# /home/user; the interpreter starts there. Paths (absolute, or relative to the current folder)
# are mapped onto it, and anything outside /home/user is refused. This is a convenience and a
# second line: the kernel (Landlock, sandbox.rs) is what keeps a script in its folder.
_HOME = "/home/user"
import os as _os

try:
    _REAL = _os.getenv("PRISME_HOME")
except AttributeError:
    _REAL = _os.environ.get("PRISME_HOME")
_cwd = [_HOME]


def _denied(p):
    return OSError(13, "Permission denied: %s (scripts use %s)" % (p, _HOME))


def _app(p):
    # The app path for p: absolute, without "." or "..".
    if not isinstance(p, str):
        if isinstance(p, bytes):
            p = p.decode()
        elif hasattr(p, "__fspath__"):
            p = p.__fspath__()
            if isinstance(p, bytes):
                p = p.decode()
        else:
            raise TypeError("expected a path, not %s" % type(p).__name__)
    if not p.startswith("/"):
        p = _cwd[0] + "/" + p
    parts = []
    for c in p.split("/"):
        if c == "" or c == ".":
            continue
        if c == "..":
            if parts:
                parts.pop()
            continue
        parts.append(c)
    return "/" + "/".join(parts)


def _real(p):
    a = _app(p)
    if a == _HOME:
        return _REAL
    if a.startswith(_HOME + "/"):
        return _REAL + a[len(_HOME):]
    raise _denied(a)


def _shown(e):
    # CPython names the file in its errors: the app path, not the disk one.
    for k in ("filename", "filename2"):
        f = getattr(e, k, None)
        if isinstance(f, str) and (f == _REAL or f.startswith(_REAL + "/")):
            try:
                setattr(e, k, _HOME + f[len(_REAL):])
            except Exception:
                pass
    return e


def _paths(f, n=1):
    # f with its first n arguments mapped. An int is a file descriptor; with dir_fd a relative
    # name is the descriptor's business, but may not climb out with "..".
    def g(*a, **k):
        a = list(a)
        for i in range(min(n, len(a))):
            p = a[i]
            if isinstance(p, int):
                continue
            if k.get("dir_fd") is not None and isinstance(p, str) and not p.startswith("/"):
                if ".." in p.split("/"):
                    raise _denied(p)
                continue
            a[i] = _real(p)
        try:
            return f(*a, **k)
        except OSError as e:
            raise _shown(e)

    return g


def _refused(name):
    def g(*a, **k):
        raise OSError(1, "Operation not permitted: %s is not available to scripts" % name)

    return g


def _getcwd():
    return _cwd[0]


def _chdir_with(chdir):
    def g(p):
        a = _app(p)
        _paths(chdir)(a)
        _cwd[0] = a

    return g


def _listdir_with(f):
    def g(p="."):
        return _paths(f)(p)

    return g


class _Entry:
    # os.scandir's entries, with the app path.
    def __init__(self, e, top):
        self._e = e
        self.name = e.name
        self.path = top.rstrip("/") + "/" + e.name if isinstance(top, str) else e.path

    def __getattr__(self, n):
        return getattr(self._e, n)

    def __fspath__(self):
        return self.path


class _Scan:
    def __init__(self, it, top):
        self._it, self._top = it, top

    def __iter__(self):
        for e in self._it:
            yield _Entry(e, self._top)

    def __enter__(self):
        return self

    def __exit__(self, *a):
        self.close()

    def close(self):
        c = getattr(self._it, "close", None)
        if c:
            c()


def _scandir_with(f):
    def g(p="."):
        if isinstance(p, int):
            return f(p)
        return _Scan(_paths(f)(p), p if isinstance(p, str) else _app(p))

    return g


# name -> how to wrap the real function.
_OS = {
    "getcwd": lambda f: _getcwd,
    "chdir": _chdir_with,
    "listdir": _listdir_with,
    "ilistdir": _listdir_with,
    "scandir": _scandir_with,
    "rename": lambda f: _paths(f, 2),
    "replace": lambda f: _paths(f, 2),
    "symlink": lambda f: _refused("symlink"),
    "link": lambda f: _refused("link"),
    "mkfifo": lambda f: _refused("mkfifo"),
    "mknod": lambda f: _refused("mknod"),
    "chroot": lambda f: _refused("chroot"),
    "system": lambda f: _refused("os.system"),
    "mount": lambda f: _refused("mount"),
    "umount": lambda f: _refused("umount"),
    "VfsPosix": lambda f: _refused("VfsPosix"),
}
for _n in (
    "stat lstat mkdir rmdir remove unlink statvfs open access chmod chown lchown utime truncate "
    "readlink pathconf listxattr getxattr setxattr removexattr"
).split():
    _OS[_n] = _paths
_IO = {"open": _paths}


class _Module:
    # A module with some functions replaced, for MicroPython, whose built-in modules are read-only.
    def __init__(self, m, new):
        self._m = m
        for n in new:
            setattr(self, n, new[n])

    def __getattr__(self, n):
        return getattr(self._m, n)


def _wrap(names, table):
    for name in names:
        try:
            m = __import__(name)
        except ImportError:
            continue
        new = {}
        for n in table:
            if hasattr(m, n):
                new[n] = table[n](getattr(m, n))
        try:
            for n in new:
                setattr(m, n, new[n])
        except (AttributeError, TypeError):
            sys.modules[name] = _Module(m, new)


if _REAL:
    _REAL = _REAL.rstrip("/") or "/"
    builtins.open = _paths(builtins.open)
    _wrap(("os", "uos"), _OS)
    _wrap(("io", "uio"), _IO)




def _ask(verb, arg=""):
    arg = str(arg).replace("\r", " ").replace("\n", " ")
    sys.stdout.write(CALL + "\n" + verb + "\n" + arg + "\n")
    sys.stdout.flush()
    r = sys.stdin.readline().rstrip("\n")
    if r.startswith("ok "):
        return r[3:]
    raise ValueError(r[6:] if r.startswith("error ") else "no answer from Pr1sme")


class _Vars:
    # The Home variables: prisme.vars["A"] = 5
    def __getitem__(self, name):
        v = _ask("get", name)
        if not v:
            raise KeyError(name)
        return float(v)

    def __setitem__(self, name, value):
        _ask("set", "%s %r" % (name, float(value)))

    def __delitem__(self, name):
        _ask("del", name)

    def __contains__(self, name):
        return name in self.keys()

    def __iter__(self):
        return iter(self.keys())

    def __len__(self):
        return len(self.keys())

    def __repr__(self):
        return _ordered(self.keys(), self.__getitem__)

    def keys(self):
        return list(_ask("names"))


def _ordered(keys, get):
    # As repr of a dict, in the order of keys: MicroPython's dicts do not keep their order.
    return "{" + ", ".join(["%r: %r" % (k, get(k)) for k in keys]) + "}"


def _num(x):
    # repr of a finite real, for a list or a matrix.
    t = type(x).__name__
    if t == "complex":
        raise ValueError("%r is not a real number" % (x,))
    if t == "str":
        raise TypeError("%r is not a number" % (x,))
    f = float(x)
    if f - f != 0:
        # nan and inf: inf - inf is nan, and nan is not 0.
        raise ValueError("%r is not a finite number" % (x,))
    return repr(f)


class _Data:
    # The lists L0-L9 (kind "L") or the matrices M0-M9 ("M"), shared with the Matrices app:
    # prisme.lists["L1"] = [1, 2, 3], prisme.matrices["M1"] = [[1, 2], [3, 4]].
    def __init__(self, kind):
        self._k = kind

    def _name(self, name):
        if not (isinstance(name, str) and len(name) == 2 and name[0] == self._k and name[1] in "0123456789"):
            what = "matrices" if self._k == "M" else "lists"
            raise ValueError("%s: %s are %s0 to %s9" % (name, what, self._k, self._k))
        return name

    def _verb(self, v):
        return self._k.lower() + v

    def __getitem__(self, name):
        v = _ask(self._verb("get"), self._name(name))
        if not v:
            raise KeyError(name)
        if self._k == "L":
            return [float(t) for t in v.split(",")]
        return [[float(t) for t in r.split(",")] for r in v.split(";")]

    def __setitem__(self, name, value):
        self._name(name)
        if self._k == "L":
            text = ",".join([_num(x) for x in value])
        else:
            rows = [[_num(x) for x in r] for r in value]
            if rows and (not rows[0] or any(len(r) != len(rows[0]) for r in rows)):
                raise ValueError("%s: the rows must all have the same length, not 0" % name)
            text = ";".join([",".join(r) for r in rows])
        _ask(self._verb("set"), name + " " + text)

    def __delitem__(self, name):
        _ask(self._verb("del"), self._name(name))

    def __contains__(self, name):
        return name in self.keys()

    def __iter__(self):
        return iter(self.keys())

    def __len__(self):
        return len(self.keys())

    def __repr__(self):
        return _ordered(self.keys(), self.__getitem__)

    def keys(self):
        v = _ask(self._verb("names"))
        return v.split(",") if v else []


# Drawing is kept here and sent a frame at a time (show), so a frame costs one request.
_ops = []
_COLORS = {
    "black": 0x000000, "white": 0xFFFFFF, "red": 0xE02020, "green": 0x20A040, "blue": 0x2050E0,
    "yellow": 0xF0D000, "orange": 0xF08000, "cyan": 0x00C0D0, "magenta": 0xD020C0, "gray": 0x808080,
}


def _col(c):
    if isinstance(c, str):
        if c not in _COLORS:
            raise ValueError("unknown colour %r (try one of %s)" % (c, ", ".join(sorted(_COLORS))))
        return _COLORS[c]
    if isinstance(c, int):
        return c & 0xFFFFFF
    r, g, b = c
    return (int(r) & 255) << 16 | (int(g) & 255) << 8 | int(b) & 255


def _op(*fields):
    _ops.append(" ".join(fields))
    if len(_ops) >= 2000:
        _show()


def _show():
    if _ops:
        frame = ";".join(_ops)
        del _ops[:]
        _ask("show", frame)


def _input(prompt=""):
    _show()
    sys.stdout.write(str(prompt))
    return _ask("input", prompt)


builtins.input = _input


def _export(f):
    # @export marks a function that Calc and the CAS may call (as HP's EXPORT); it changes
    # nothing in the program itself.
    return f


builtins.export = _export


class _GraphRequest:
    # What prisme.graph() gives. Returned by a function Calc or the CAS call, it adds these
    # equations to the Graph app and opens its plot (programs.rs).
    def __init__(self, exprs):
        self.exprs = exprs

    def __repr__(self):
        return "graph(%s)" % ", ".join(repr(e) for e in self.exprs)


def _graph(*exprs):
    if not exprs:
        raise ValueError("graph: give an equation, graph('x^2')")
    for e in exprs:
        if not isinstance(e, str):
            raise TypeError("graph: equations are str, as typed in Graph: graph('x^2')")
    return _GraphRequest([e.replace("\x1f", " ").replace("\n", " ") for e in exprs])


def _nums(r):
    out = []
    for x in r:
        if not isinstance(x, (int, float)):
            raise TypeError
        out.append(repr(float(x)))
    return ",".join(out)


def _prisme_answer(r):
    # A function's answer on one line, for Calc and the CAS (programs.rs, Value): a number as
    # repr writes it, else a letter (L list, M matrix, S str, G graph, ! anything else) then
    # the rest.
    if isinstance(r, (bool, int, float)):
        return repr(float(r))
    if isinstance(r, str):
        return "S" + r.replace("\\", "\\\\").replace("\n", "\\n")
    if isinstance(r, _GraphRequest):
        return "G" + "\x1f".join(r.exprs)
    if isinstance(r, (list, tuple)):
        try:
            if r and all(isinstance(x, (list, tuple)) for x in r):
                return "M" + ";".join(_nums(x) for x in r)
            return "L" + _nums(r)
        except TypeError:
            pass
    return "!" + type(r).__name__


builtins._prisme_answer = _prisme_answer

try:
    from time import monotonic as _monotonic
except ImportError:
    # MicroPython: milliseconds since start.
    from time import ticks_ms as _ticks, ticks_diff as _diff

    _t0 = _ticks()

    def _monotonic():
        return _diff(_ticks(), _t0) / 1000


# Menus, forms and messages (dialog.rs): the parts of a request split by _SEP, a form field's
# label and default by _SUB.
_SEP = "\x1f"
_SUB = "\x1e"


def _part(s):
    s = str(s)
    for c in "\x1d\x1e\x1f":
        s = s.replace(c, " ")
    return s


def _field(f):
    # (kind letter, parts) for a (label, default) pair. bool is checked before int: it is one.
    label, d = f
    if isinstance(d, bool):
        return "b", [label, "1" if d else "0"], d
    if isinstance(d, int):
        return "i", [label, str(d)], d
    if isinstance(d, float):
        return "f", [label, repr(d)], d
    if isinstance(d, str):
        return "s", [label, d], d
    if isinstance(d, (list, tuple)) and d and all(isinstance(o, str) for o in d):
        return "c", [label] + list(d), d
    raise TypeError("form: %r: the default must be a number, a bool, a str or a list of str" % (label,))


def _value(kind, d, v):
    if kind == "b":
        return v == "1"
    if kind == "i":
        return int(v)
    if kind == "f":
        return float(v)
    if kind == "c":
        return d[int(v)]
    return v


class _Prisme:
    # The prisme module. An instance, since MicroPython cannot create module objects.
    __name__ = "prisme"
    __all__ = [
        "cas", "calc", "vars", "lists", "matrices", "angle", "WIDTH", "HEIGHT", "clear", "pixel", "line", "rect",
        "circle", "text", "show", "key", "wait_key", "is_down", "touch", "monotonic", "sleep",
        "export", "graph",
        "menu", "form", "message",
    ]
    vars = _Vars()
    lists = _Data("L")
    matrices = _Data("M")
    export = staticmethod(_export)
    graph = staticmethod(_graph)
    # The drawing area, in pixels: the screen below the top bar.
    WIDTH = 320
    HEIGHT = 226

    @staticmethod
    def clear(color="white"):
        del _ops[:]
        _op("C", str(_col(color)))

    @staticmethod
    def pixel(x, y, color="black"):
        _op("P", str(int(x)), str(int(y)), str(_col(color)))

    @staticmethod
    def line(x0, y0, x1, y1, color="black"):
        _op("L", str(int(x0)), str(int(y0)), str(int(x1)), str(int(y1)), str(_col(color)))

    @staticmethod
    def rect(x, y, w, h, color="black", fill=False):
        _op("R", str(int(x)), str(int(y)), str(int(w)), str(int(h)), str(_col(color)), "1" if fill else "0")

    @staticmethod
    def circle(x, y, r, color="black", fill=False):
        _op("O", str(int(x)), str(int(y)), str(int(r)), str(_col(color)), "1" if fill else "0")

    @staticmethod
    def text(s, x, y, color="black"):
        s = str(s).replace("%", "%25").replace(";", "%3B").replace("\n", "%0A")
        _op("T", str(int(x)), str(int(y)), str(_col(color)), s)

    @staticmethod
    def show():
        _show()

    @staticmethod
    def key():
        # The next key pressed, or None. What was drawn shows first.
        _show()
        return _ask("key") or None

    @staticmethod
    def wait_key():
        _show()
        return _ask("wait_key")

    @staticmethod
    def is_down(name):
        return _ask("is_down", name) == "1"

    @staticmethod
    def touch():
        t = _ask("touch")
        if not t:
            return None
        x, y = t.split()
        return int(x), int(y)

    @staticmethod
    def monotonic():
        return _monotonic()

    @staticmethod
    def sleep(seconds):
        _show()
        import time

        time.sleep(seconds)

    @staticmethod
    def menu(title, items):
        # The index picked (from 0), or None for Esc.
        items = [_part(i) for i in items]
        if not items:
            raise ValueError("menu: no items")
        _show()
        r = _ask("menu", _SEP.join([_part(title)] + items))
        return int(r) if r else None

    @staticmethod
    def form(title, fields):
        # {label: value}, the values of the defaults' types, or None for Esc. A plain dict, so it
        # compares and converts as one; MicroPython's dicts print in their own order, not the fields'.
        fields = [_field(f) for f in fields]
        if not fields:
            raise ValueError("form: no fields")
        parts = [_part(title)]
        for kind, p, d in fields:
            parts.append(kind + _SUB.join([_part(x) for x in p]))
        _show()
        r = _ask("form", _SEP.join(parts))
        if not r.startswith("="):
            return None
        values = r[1:].split(_SEP)
        out = {}
        for i in range(len(fields)):
            kind, p, d = fields[i]
            out[p[0]] = _value(kind, d, values[i])
        return out

    @staticmethod
    def message(text):
        # Shows text in a box until a key.
        _show()
        _ask("message", _part(text).replace("\n", "\x1d"))

    @staticmethod
    def cas(expr, approx=False):
        return _ask("approx" if approx else "cas", expr)

    @staticmethod
    def calc(expr):
        return float(_ask("calc", expr))

    @staticmethod
    def angle():
        return _ask("angle")


sys.modules["prisme"] = _Prisme()
_g = {"__name__": "__main__"}
# As on a calculator: the math functions without a prefix, and ln for the natural log.
exec("from math import *\nln = log", _g)


def _reply(status):
    sys.stdout.write(MARK + "\n" + status + "\n")
    sys.stdout.flush()


def _name():
    impl = sys.implementation
    v = impl.version
    n = "MicroPython" if impl.name == "micropython" else "Python"
    return "%s %d.%d.%d" % (n, v[0], v[1], v[2])


# Modules offered in the Toolbox, if this interpreter has them.
_MODULES = (
    "prisme math cmath random time datetime statistics fractions decimal itertools functools "
    "collections heapq bisect array struct json re string os sys"
).split()
_preset = set(_g)
_available = None


def _has(name):
    if name in sys.modules:
        return True
    try:
        from importlib.util import find_spec
    except ImportError:
        find_spec = None
    try:
        # MicroPython has no find_spec: importing is the only way to know.
        return find_spec(name) is not None if find_spec else bool(__import__(name))
    except Exception:
        return False


def _holds(get, names):
    # Functions first, as "f name", then the rest, "v name". Exceptions are left out.
    f, v = [], []
    for n in sorted(names):
        if n.startswith("_"):
            continue
        try:
            x = get(n)
        except Exception:
            continue
        if isinstance(x, type) and issubclass(x, BaseException) or _is_module(x):
            continue
        (f if callable(x) else v).append(n)
    for n in f:
        print("f", n)
    for n in v:
        print("v", n)


def _is_module(x):
    return isinstance(x, (type(sys), _Prisme, _Module))


def _names():
    # Lines: "a module" it could import, "m name" an imported module then what it holds,
    # "d" then what the session defined.
    global _available
    if _available is None:
        _available = [m for m in _MODULES if _has(m)]
    for m in _available:
        print("a", m)
    for n in sorted(_g):
        m = _g[n]
        if _is_module(m) and not n.startswith("_"):
            print("m", n)
            _holds(lambda k: getattr(m, k), getattr(m, "__all__", None) or dir(getattr(m, "_m", m)))
    print("d")
    _holds(_g.get, [n for n in _g if n not in _preset])


def _line(e):
    # Where in the code the error is, if it is in the code that was run.
    n = None
    tb = getattr(e, "__traceback__", None)
    while tb is not None:
        if tb.tb_frame.f_code.co_filename == "<shell>":
            n = tb.tb_lineno
        tb = tb.tb_next
    if n is None and isinstance(e, SyntaxError) and getattr(e, "filename", None) == "<shell>":
        n = e.lineno
    if n is None and hasattr(sys, "print_exception"):
        # MicroPython: the line is in the printed traceback.
        import io

        buf = io.StringIO()
        sys.print_exception(e, buf)
        for l in buf.getvalue().split("\n"):
            if '"<shell>", line ' in l:
                n = int(l.split("line ")[1].split(",")[0])
    return n


_src = []
while True:
    line = sys.stdin.readline()
    if not line:
        break
    line = line[:-1] if line.endswith("\n") else line
    if line.startswith("L"):
        _src.append(line[1:])
        continue
    if line == "N":
        _reply(_name())
        continue
    if line == "M":
        _names()
        _reply("ok")
        continue
    lines = len(_src)
    src = "\n".join(_src) + "\n"
    _src = []
    status = "ok"
    try:
        try:
            code = compile(src, "<shell>", "single")
        except SyntaxError:
            code = compile(src, "<shell>", "exec")
        exec(code, _g)
    except SystemExit:
        pass
    except BaseException as e:
        del _ops[:]
        msg = type(e).__name__
        text = e.msg if isinstance(e, SyntaxError) and getattr(e, "msg", None) else str(e)
        if isinstance(e, KeyError) and len(e.args) == 1:
            # CPython shows the key's repr, MicroPython the key itself: KeyError: 'A' on both.
            text = repr(e.args[0])
        if text:
            msg += ": " + text
        n = _line(e) if lines > 1 else None
        if n:
            # For the Program app to go to the line. One-line entries need no line number.
            msg += " (line %d)" % n
        status = "error " + msg.replace("\n", " ")
    if status == "ok":
        # What was drawn and not shown yet appears when the script ends.
        try:
            _show()
        except BaseException:
            del _ops[:]
    sys.stdout.flush()
    _reply(status)
