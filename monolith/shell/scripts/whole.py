"""whole.py: how the scripts here change a config: a whole file or none of it, and one at a time.

The shell runs several of them at once (window opacity and app rules both live in niri's window
rules): each read the file, and the one that wrote last took the other's lines away. One that
read while another had just emptied the file wrote back nothing but its own."""
import contextlib
import os
import tempfile
import time


def write(path, text):
    """a whole file or none of it; through a link, and with the rights the old one had"""
    real = os.path.realpath(path)
    os.makedirs(os.path.dirname(real), exist_ok=True)
    fd, tmp = tempfile.mkstemp(dir=os.path.dirname(real), prefix=".monolith-")
    try:
        with os.fdopen(fd, "w", encoding="utf-8", errors="surrogateescape", newline="") as f:
            f.write(text)
        os.chmod(tmp, os.stat(real).st_mode & 0o7777 if os.path.exists(real) else 0o644)
        os.replace(tmp, real)
    except BaseException:
        if os.path.exists(tmp):
            os.unlink(tmp)
        raise


@contextlib.contextmanager
def one_at_a_time(wait=15):
    """the configs are this process's alone till it's done. After `wait` seconds it goes on all the
    same (another one hangs): better late than never"""
    f = None
    try:
        import fcntl
        d = os.environ.get("XDG_RUNTIME_DIR") or tempfile.gettempdir()
        fd = os.open(os.path.join(d, "monolith-configs-%d.lock" % os.getuid()), os.O_CREAT | os.O_RDWR | getattr(os, "O_NOFOLLOW", 0), 0o600)
        f = os.fdopen(fd, "r+")
        end = time.monotonic() + wait
        while True:
            try:
                fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
                break
            except BlockingIOError:
                if time.monotonic() > end:
                    break
                time.sleep(0.02)
    except (ImportError, OSError):
        pass
    try:
        yield
    finally:
        if f:
            f.close()
