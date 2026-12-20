# Runs inside the interpreter (MicroPython or CPython), talking to Pr1sme over stdin/stdout.
# A request is lines "L<source line>" ending with "E"; "N" asks for the version. Each reply is
# the program's own output followed by a line holding MARK, then "ok" or the error.
import sys
import builtins

MARK = "\x00\x01prisme\x01\x00"


def _no_input(prompt=""):
    raise OSError("input() is not supported yet")


builtins.input = _no_input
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
