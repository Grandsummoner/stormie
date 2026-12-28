#!/usr/bin/env python3
"""Turn stock's drum kits and multisamples into Shokado presets (docs/shokado/formats.md).

  tools/port_presets.py <stock folder> <output folder>

Reads <stock folder>/Patches/OneShots/*/patch.xml and .../SampInst/*/patch.xml, and writes
<output folder>/Presets/<Drum kits or Multisamples>/<preset>.json, for the same folder on the
card. The samples stay in stock's /Patches, and the presets name them by their full paths.
What the numbers in stock's files mean is in docs/bento/presets.md.
"""

import json
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

PADS = 16
# SAMPLE_PATH in proto/src/project.rs.
LONGEST_PATH = 96
# Stock's envelope knobs, 0 to 1000, are cubed and go up to this.
LONGEST_MS = 38_000
# What a field is when a preset leaves it out.
ENVELOPE = {"attack_ms": 0, "decay_ms": 0, "sustain": 100, "release_ms": 10}
SOUND = {
    "gain_db": 0,
    "pan": 0,
    "tune_cents": 0,
    "choke": 0,
    "voices": 0,
    "velocity": 100,
    "drive": 0,
    "loop_fade": 0,
}
# Stock's voice settings: one, or so many at once. 0 is no limit.
VOICES = (1, 2, 4, 6, 8, 0)


def milliseconds(knob):
    return round(LONGEST_MS * (knob / 1000) ** 3)


def filter_of(params):
    """Below 0 is a low-pass, above it a high-pass, and each is wide open next to 0."""
    knob = int(params["dualfilcutoff"])
    if knob == 0:
        return None
    steps = knob if knob > 0 else 1000 + knob
    kind = "highpass" if knob > 0 else "lowpass"
    return {
        "type": kind,
        "cutoff_hz": round(20 * 2 ** (steps / 100)),
        "resonance": round(int(params["res"]) / 10),
    }


def mode_of(params):
    # 0 plays to the end. The others play while held, which includes stock's "none".
    if params["samtrigtype"] == "0":
        return "oneshot"
    return "loop" if params["loopmodes"] == "1" else "gate"


def number(value):
    """Without ".0" on whole numbers."""
    return int(value) if value == int(value) else value


def sound(params):
    """The settings of a pad or an instrument, without those that are as usual."""
    values = {
        "gain_db": number(int(params["gaindb"]) / 1000),
        "pan": round(int(params["panpos"]) / 10),
        "tune_cents": round(int(params["pitch"]) / 10),
        "choke": int(params["chokegrp"]),
        "voices": VOICES[int(params["polymode"])],
        "velocity": round(int(params["velamount"]) / 10),
        "drive": round(int(params["overdrive"]) / 10),
        "loop_fade": round(int(params["loopfadeamt"]) / 10),
    }
    out = {name: value for name, value in values.items() if value != SOUND[name]}
    envelope = {
        "attack_ms": milliseconds(int(params["envattack"])),
        "decay_ms": milliseconds(int(params["envdecay"])),
        "sustain": round(int(params["envsus"]) / 10),
        "release_ms": milliseconds(int(params["envrel"])),
    }
    if envelope != ENVELOPE:
        out["envelope"] = envelope
    if found := filter_of(params):
        out["filter"] = found
    return out


def part(params, loops):
    """Which part of which file."""
    start = int(params["samstart"])
    out = {
        "sample": params["filename"].replace("\\", "/"),
        "start": start,
        "end": start + int(params["samlen"]),
    }
    if loops:
        out["loop"] = [int(params["loopstart"]), int(params["loopend"])]
    return out


def cells(path):
    """Stock's list: each instrument, followed by the samples it plays."""
    found = []
    for cell in ET.fromstring(path.read_text(encoding="utf-8-sig")).iter("cell"):
        params = cell.find("params").attrib
        if cell.get("type") == "saminst":
            found.append((params, []))
        elif cell.get("type") == "samasst":
            found[-1][1].append(params)
    return found


def drumkit(path):
    pads = []
    for params, samples in cells(path):
        if not samples:
            continue
        if len(samples) != 1:
            raise ValueError(f"a pad with {len(samples)} samples")
        mode = mode_of(params)
        pad = {
            "pad": int(params["celldisppos"]) + 1,
            **part(samples[0], mode == "loop"),
        }
        if mode != "oneshot":
            pad["mode"] = mode
        pads.append(pad | sound(params))
    pads.sort(key=lambda pad: pad["pad"])
    numbers = [pad["pad"] for pad in pads]
    if len(set(numbers)) != len(numbers) or not all(1 <= n <= PADS for n in numbers):
        raise ValueError(f"pads {numbers}")
    return {"shokado": "drumkit", "version": 1, "pads": pads}


def zone(params, loops):
    keys = [int(params["keyrangebottom"]), int(params["keyrangetop"])]
    # Stock counts from 0 and up to 128, a note that sounds has 1 to 127.
    velocities = [
        max(1, int(params["velrangebottom"])),
        min(127, int(params["velrangetop"])),
    ]
    out = {**part(params, loops), "root": int(params["rootnote"]), "keys": keys}
    if velocities != [1, 127]:
        out["velocities"] = velocities
    return out


def multisample(path):
    ((params, samples),) = [found for found in cells(path) if found[1]]
    mode = mode_of(params)
    zones = [zone(sample, mode == "loop") for sample in samples]
    zones.sort(
        key=lambda one: (
            one["root"],
            one["keys"],
            one.get("velocities", [1, 127]),
            one["sample"],
        )
    )
    return {
        "shokado": "multisample",
        "version": 1,
        "mode": mode,
        **sound(params),
        "zones": zones,
    }


def full_paths(preset, folder):
    """The preset with its samples named from the top of the card."""
    for one in preset.get("pads") or preset["zones"]:
        one["sample"] = f"{folder}/{one['sample']}"
        if len(one["sample"].encode()) > LONGEST_PATH:
            raise ValueError(f"{one['sample']} is too long")
    return preset


def text(preset):
    """JSON with one pad or zone to a line."""
    listed = "pads" if "pads" in preset else "zones"
    head = [
        f"  {json.dumps(name)}: {json.dumps(value)},"
        for name, value in preset.items()
        if name != listed
    ]
    body = ",\n".join(
        f"    {json.dumps(one, ensure_ascii=False)}" for one in preset[listed]
    )
    return "\n".join(["{", *head, f'  "{listed}": [', body, "  ]", "}", ""])


def port(stock, out):
    done = {}
    for group, folder, convert in (
        ("OneShots", "Drum kits", drumkit),
        ("SampInst", "Multisamples", multisample),
    ):
        for path in sorted(stock.glob(f"Patches/{group}/*/patch.xml")):
            name = path.parent.name
            to = out / "Presets" / folder / f"{name}.json"
            try:
                preset = full_paths(convert(path), f"/Patches/{group}/{name}")
            except (ValueError, KeyError, IndexError) as why:
                sys.exit(f"{path}: {why!r}")
            to.parent.mkdir(parents=True, exist_ok=True)
            to.write_text(text(preset), encoding="utf-8")
            done[folder] = done.get(folder, 0) + 1
    return done


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    print(port(Path(sys.argv[1]), Path(sys.argv[2])))
