"""Shared by the stories of the update after the next one: ropes that look like rope, a glint for whoever aims at one, a server that says less."""
from a47 import *
def seat_names(p): return [d['label'] for k,d in p.nodes().items() if 'lobby.team.' in k]
