"""Reference acceptance gate, independent of resolver cancellation and transport."""
from dataclasses import dataclass


@dataclass(frozen=True)
class Ticket:
    session: str
    generation: int
    item: str


class NextResult:
    def __init__(self, session):
        self.session = session
        self.generation = 0
        self.current = None
        self.ready = None
        self.dropped = 0

    def invalidate(self):
        self.generation += 1
        self.current = None
        self.ready = None

    def request(self, item):
        self.invalidate()
        self.current = Ticket(self.session,self.generation,item)
        return self.current

    def resolve(self, ticket, synthetic_data):
        if ticket is None or ticket!=self.current or self.ready is not None:
            self.dropped += 1
            return False
        self.ready = synthetic_data
        return True

    def take(self, ticket):
        if ticket!=self.current or self.ready is None:
            return None
        value,self.ready = self.ready,None
        self.current = None
        return value
