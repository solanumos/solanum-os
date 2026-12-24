import os
import time

from orca import focus_manager, input_event_manager
from orca.ax_object import AXObject
from orca.ax_text import AXText
from orca.ax_utilities import AXUtilities
from orca.scripts import default

STEP = 0.4
URGENT = 2
HIDDEN = "*"
DOTS = "\u25cf\u2022\u2731\u273a"

os.environ["DISPLAY"] = ""
input_event_manager.InputEventManager.start_key_watcher = lambda self: None

said = [0.0]
moved = default.Script.locus_of_focus_changed
announced = default.Script.on_announcement
inserted = default.Script.on_text_inserted
deleted = default.Script.on_text_deleted


def on_moved(self, event, old_focus, new_focus):
    if time.monotonic() - said[0] > STEP:
        self.presentationInterrupt()
    return moved(self, event, old_focus, new_focus)


def on_announced(self, event):
    if event.detail1 == URGENT:
        self.presentationInterrupt()
    said[0] = time.monotonic()
    return announced(self, event)


def secret(field):
    return AXObject.find_ancestor_inclusive(field, AXUtilities.is_password_text) is not None


def hides(reads):
    def hidden(field, *span):
        text = reads(field, *span)
        return HIDDEN * len(text) if text and secret(field) else text

    return staticmethod(hidden)


def echo(script, event):
    field, letter = event.source, event.any_data
    if not isinstance(letter, str) or len(letter) != 1:
        return
    focus = focus_manager.get_manager().get_locus_of_focus()
    if field != focus and not AXUtilities.is_focused(field):
        return
    script.presentationInterrupt()
    script.speak_character(HIDDEN if letter in DOTS or secret(field) else letter)


def on_inserted(self, event):
    inserted(self, event)
    echo(self, event)


def on_deleted(self, event):
    deleted(self, event)
    echo(self, event)


AXText.get_substring = hides(AXText.get_substring)
AXText.get_all_text = hides(AXText.get_all_text)
default.Script.locus_of_focus_changed = on_moved
default.Script.on_announcement = on_announced
default.Script.on_text_inserted = on_inserted
default.Script.on_text_deleted = on_deleted
