# written by univenv into each project's site packages
# do not edit: `univenv sync` rewrites it
# 
# python runs this at start-up (the last line of _univenv.pth says `import _univenv_hook`)
# it does two small things:
#   1. warns, once, if a pod this project needs is missing (archived after being dormant);
#   2. when Python exits, records which pods are REALLY imported, by updating the time of one emptty marker file per pod in ~/univenv/usage/. `univenv gc` reads those times


import atexit
import os
import sys


_HERE = os.path.dirname(os.path.abspath(__file__))
_STORE = _USAGE = ""
_PODS = []

try:
    with open(os.path.join(_HERE, "_univenv.txt"), encoding="utf-8") as _f:
        for _line in _f:
            _key, _, _value = _line.rstrip("\n").partition("=")
            if _key == "store":
                _STORE = _value
            elif _key == "usage":
                _USAGE = _value
            elif _key == "pod":
                _PODS.append(_value)
except OSError:
    pass


def _check_missing():
    missing = [p for p in _PODS if not os.path.isdir(os.path.join(_STORE, *p.split("==")))]
    if missing:
        sys.stderr.write(
            "univenv: these packages were archived after being unused for a long time:\n " + "\n ".join(missing) + "\nunivenv: run `univenv restore` in this project to bring them back (no internet needed)\n"
        )


def _record_usage():
    prefix = _STORE + os.sep
    used = set()
    for module in list(sys.modules.values()):
        path = getattr(module, "__file__", None)
        if path and path.startswith(prefix):
            parts = path[len(prefix):].split(os.sep)    # name, version, tag, rest...
            if len(parts) > 3:
                used.add("==".join(parts[:3]))
    for pod in used:
        marker = os.path.join(_USAGE, pod)
        try: 
            with open(marker, "a"):
                pass
            os.utime(marker)
        except OSError:
            pass    # never break the user's program because of bookkeeping


if _STORE:
    _check_missing()
    atexit.register(_record_usage)