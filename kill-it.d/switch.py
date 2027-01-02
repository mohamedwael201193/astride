"""The network between the servers of `kill-it`: a switch that takes no right on this computer.

Each server's card is a stream to a socket here, so whoever sends more than another one takes waits for it, as on a wire, and
nothing is lost on the way. It learns behind which stream an address is, and sends what it does not know yet to all.

    switch.py SOCKET"""

import selectors
import socket
import sys

# So much may wait for a server. Whoever sent it is not listened to until half of that is gone.
MOST = 4 << 20
known, cards, every = {}, [], selectors.DefaultSelector()


class Card:
    def __init__(self, line):
        self.line, self.came, self.goes = line, bytearray(), bytearray()
        # Who waits for this one, and for how many this one waits.
        self.held, self.waits = set(), 0
        line.setblocking(False)
        self.is_here, self.is_asked = True, False
        cards.append(self)
        self.asks()

    def asks(self):
        if self.is_here:
            what = (selectors.EVENT_WRITE if self.goes else 0) | (0 if self.waits else selectors.EVENT_READ)
            if self.is_asked:
                every.unregister(self.line)
            # One that waits for another and has nothing to take is asked nothing.
            self.is_asked = bool(what)
            if what:
                every.register(self.line, what, self)

    def frees(self):
        for one in self.held:
            one.waits -= 1
            one.asks()
        self.held.clear()

    def leaves(self):
        if self.is_asked:
            every.unregister(self.line)
        self.is_here = False
        cards.remove(self)
        self.line.close()
        self.frees()
        for address in [address for address, card in known.items() if card is self]:
            del known[address]
        for one in cards:
            one.held.discard(self)

    def takes(self, packet, by):
        self.goes += packet
        if len(self.goes) > MOST and by not in self.held:
            self.held.add(by)
            by.waits += 1

    def sends(self):
        sent = self.line.send(memoryview(self.goes)[: 1 << 20])
        del self.goes[:sent]
        if len(self.goes) < MOST // 2:
            self.frees()

    def hears(self):
        more = self.line.recv(1 << 20)
        if not more:
            raise ConnectionResetError
        came, at = self.came + more, 0
        # Each packet stands behind its length, in four bytes.
        while len(came) - at >= 4 and len(came) - at - 4 >= (size := int.from_bytes(came[at : at + 4], "big")):
            packet = came[at : at + 4 + size]
            at += 4 + size
            to, by = bytes(packet[4:10]), bytes(packet[10:16])
            known[by] = self
            one = known.get(to)
            if one is None or to[0] & 1:
                for other in cards:
                    if other is not self:
                        other.takes(packet, self)
                        other.asks()
            elif one is not self:
                one.takes(packet, self)
                one.asks()
        self.came = came[at:]
        self.asks()


def main():
    listens = socket.socket(socket.AF_UNIX)
    listens.bind(sys.argv[1])
    listens.listen()
    every.register(listens, selectors.EVENT_READ, None)
    while True:
        for key, what in every.select():
            if key.data is None:
                Card(listens.accept()[0])
                continue
            if not key.data.is_here:
                continue
            try:
                if what & selectors.EVENT_READ and not key.data.waits:
                    key.data.hears()
                if what & selectors.EVENT_WRITE and key.data.goes:
                    key.data.sends()
                    key.data.asks()
            except BlockingIOError:
                pass
            except OSError:
                # Its server has no power any more.
                key.data.leaves()


if __name__ == "__main__":
    main()
