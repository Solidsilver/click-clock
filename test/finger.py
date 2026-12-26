"""A pointer for the test compositor, without any library: it speaks Wayland itself."""
import os, socket, struct, time

WIDTH, HEIGHT = 360, 780


class Finger:
    def __init__(self):
        self.socket = socket.socket(socket.AF_UNIX)
        self.socket.connect(os.path.join(os.environ["XDG_RUNTIME_DIR"], os.environ["WAYLAND_DISPLAY"]))
        self.send(1, 1, struct.pack("I", 2))  # wl_display.get_registry
        self.send(1, 0, struct.pack("I", 3))  # wl_display.sync
        data, manager = b"", None
        while True:
            data += self.socket.recv(65536)
            done = False
            while len(data) >= 8 and len(data) >= (size := struct.unpack_from("I", data, 4)[0] >> 16):
                object, code = struct.unpack_from("I", data)[0], struct.unpack_from("I", data, 4)[0] & 0xffff
                if object == 2 and code == 0:
                    name, length = struct.unpack_from("II", data, 8)
                    if data[16:16 + length - 1] == b"zwlr_virtual_pointer_manager_v1": manager = name
                done |= object == 3
                data = data[size:]
            if done: break
        interface = b"zwlr_virtual_pointer_manager_v1\0"
        self.send(2, 0, struct.pack("II", manager, len(interface)) + interface.ljust((len(interface) + 3) // 4 * 4, b"\0") + struct.pack("II", 1, 4))
        self.send(4, 0, struct.pack("II", 0, 5))

    def send(self, object, code, of=b""):
        self.socket.sendall(struct.pack("II", object, (len(of) + 8) << 16 | code) + of)

    def now(self): return int(time.monotonic() * 1000) & 0xffffffff

    def move(self, x, y):
        self.send(5, 1, struct.pack("IIIII", self.now(), int(x * 10), int(y * 10), WIDTH * 10, HEIGHT * 10))
        self.send(5, 4)

    def press(self, down):
        self.send(5, 2, struct.pack("III", self.now(), 0x110, int(down)))
        self.send(5, 4)

    def tap(self, x, y):
        self.move(x, y); time.sleep(0.05)
        self.press(True); time.sleep(0.05)
        self.press(False)

    def drag(self, x, y, to_x, to_y, seconds=0.3, rest=0.1):
        self.move(x, y); time.sleep(0.05)
        self.press(True)
        steps = max(int(seconds / 0.016), 2)
        for n in range(1, steps + 1):
            time.sleep(0.016)
            self.move(x + (to_x - x) * n / steps, y + (to_y - y) * n / steps)
        time.sleep(rest)
        self.press(False)
