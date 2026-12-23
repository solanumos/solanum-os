import os
import time

from orca import input_event_manager
from orca.scripts import default

STEP = 0.4
URGENT = 2

os.environ["DISPLAY"] = ""
input_event_manager.InputEventManager.start_key_watcher = lambda self: None

said = [0.0]
moved = default.Script.locus_of_focus_changed
announced = default.Script.on_announcement


def on_moved(self, event, old_focus, new_focus):
    if time.monotonic() - said[0] > STEP:
        self.presentationInterrupt()
    return moved(self, event, old_focus, new_focus)


def on_announced(self, event):
    if event.detail1 == URGENT:
        self.presentationInterrupt()
    said[0] = time.monotonic()
    return announced(self, event)


default.Script.locus_of_focus_changed = on_moved
default.Script.on_announcement = on_announced
