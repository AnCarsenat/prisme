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


def _no_input(prompt=""):
    raise OSError("input() is not supported yet")


builtins.input = _no_input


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
        return repr({n: self[n] for n in self.keys()})

    def keys(self):
        return list(_ask("names"))


class _Prisme:
    # The prisme module. An instance, since MicroPython cannot create module objects.
    __name__ = "prisme"
    __all__ = ["cas", "calc", "vars", "angle"]
    vars = _Vars()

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
    return isinstance(x, (type(sys), _Prisme))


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
            _holds(lambda k: getattr(m, k), getattr(m, "__all__", None) or dir(m))
    print("d")
    _holds(_g.get, [n for n in _g if n not in _preset])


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
        msg = type(e).__name__
        if str(e):
            msg += ": " + str(e)
        status = "error " + msg.replace("\n", " ")
    sys.stdout.flush()
    _reply(status)
