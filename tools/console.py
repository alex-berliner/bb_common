#!/usr/bin/env python3
"""console.py <seconds> [line ...]: send lines to the board's console, print what it says.
Needs pyserial. ':help' lists the board's own commands. Port: $PORT or /dev/ttyACM0."""
import os
import sys
import time

import serial

s = serial.Serial(os.environ.get("PORT", "/dev/ttyACM0"), 115200, timeout=0.1)
s.dtr = True
end = time.time() + float(sys.argv[1])
queue, next_at = sys.argv[2:], time.time() + 0.5
while time.time() < end:
    try:
        data = s.read(4096)
        if queue and time.time() > next_at:
            print(f">>> {queue[0]}")
            s.write((queue.pop(0) + "\r\n").encode())
            next_at = time.time() + 0.4
    except serial.SerialException:
        sys.exit("board disconnected")
    print(data.decode("utf-8", "replace"), end="", flush=True)
