#!/usr/bin/env python3
"""Monolith's installer: what sudo runs when it wants the password while the full-screen display is
up (SUDO_ASKPASS). It asks the display, which has the password you gave it at the start or puts
its password page up, and hands the answer to sudo. Nothing is kept or written anywhere."""
import os
import socket
import sys


def main():
    path = os.environ.get("MONOLITH_ASK_SOCK", "")
    if not path:
        return 1
    try:
        k = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        k.connect(path)
        data = b""
        while True:
            b = k.recv(4096)
            if not b:
                break
            data += b
    except OSError:
        return 1
    if not data.strip(b"\n"):
        return 1
    sys.stdout.buffer.write(data if data.endswith(b"\n") else data + b"\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
