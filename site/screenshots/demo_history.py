#!/usr/bin/env python3
"""The made-up day of the screenshots: the minute history, the most active processes of each minute
and the last alerts of a computer that compiled, played and was closed at lunch.

    python3 demo_history.py CONFIG_DIR
"""
import math
import random
import sys
import time
from pathlib import Path

out = Path(sys.argv[1])
random.seed(11)
GB, MB = 1 << 30, 1 << 20
now = int(time.time() // 60) * 60
MINUTES = 24 * 60

KEYS = ["cpu_usage", "cpu_user", "cpu_system", "cpu_temperature", "memory_used", "memory_cached",
        "disk_read", "disk_write", "net_received", "net_sent", "gpu_usage:0", "gpu_temperature:0",
        "power_total", "fullest_volume"]


def between(hours, start, end):
    return end <= hours <= start


def ramp(hours, start, end, edge=0.25):
    """1 between two moments, in hours ago, with soft ends."""
    return max(0.0, min(1.0, (start - hours) / edge, (hours - end) / edge))


rows, tops, temperature = ["time\t" + "\t".join(KEYS)], [], 44.0
HOT = 80
hot = []  # [from, until, highest] of each time the processor was over it
for ago in range(MINUTES, 0, -1):
    hours = ago / 60
    noise = random.random
    build = max(ramp(hours, 5.2, 4.3), 0.8 * ramp(hours, 2.6, 2.1), 0.7 * ramp(hours, 18, 16.5))
    game = max(ramp(hours, 1.5, 0.5), ramp(hours, 21.5, 20))
    copy = max(ramp(hours, 3.5, 3.1, 0.05), ramp(hours, 12.3, 12, 0.05))
    download = max(ramp(hours, 3.9, 3.4, 0.1), ramp(hours, 14.5, 14, 0.1))
    slow = math.sin(ago / 37) * 0.5 + 0.5
    user = 0.05 + 0.05 * slow + build * (0.62 + 0.2 * noise()) + game * (0.26 + 0.09 * noise())
    user += 0.05 * noise() + (0.16 if noise() > 0.965 else 0)
    system = 0.02 + 0.02 * noise() + 0.09 * build + 0.05 * copy + 0.03 * game
    usage = min(0.99, user + system)
    gpu = 0.03 + 0.03 * noise() + game * (0.72 + 0.16 * noise())
    temperature += (43 + 46 * usage + 14 * game - temperature) * 0.22
    if between(hours, 11.4, 9.2):
        continue
    at = now - ago * 60
    if temperature > HOT:
        if not hot or at - hot[-1][1] > 1200:
            hot.append([at, at, temperature])
        hot[-1][1:] = [at, max(hot[-1][2], temperature)]
    values = [
        usage, user, system, temperature,
        (8.6 + 1.1 * slow + 4.6 * build + 5.4 * game) * GB, (9.5 + 1.6 * slow + 3 * build) * GB,
        (2 * noise() ** 6 + 260 * copy * (0.7 + 0.3 * noise()) + 45 * build * noise()) * MB,
        (3 * noise() ** 5 + 90 * build * noise() + 190 * copy * (0.6 + 0.4 * noise())) * MB,
        (0.5 * noise() ** 4 + 38 * download * (0.75 + 0.25 * noise()) + 0.8 * game) * MB,
        (0.2 * noise() ** 4 + 1.6 * download * noise() + 0.3 * game) * MB,
        gpu, 41 + 31 * game + 2 * noise(), 12 + 38 * usage + 60 * game + 3 * noise(), 0.71,
    ]
    rows.append(f"{at}\t" + "\t".join(f"{value:.5g}" for value in values))
    if ago > MINUTES - 1:
        continue
    cpu = {"firefox": 2.2 + 2 * slow, "code": 1.6, "rustc": 62 * build, "cargo": 2.5 * build,
           "supertuxkart": 27 * game, "gnome-shell": 0.9, "steam": 0.6 * game, "rsync": 5 * copy}
    ram = {"firefox": 2100, "code": 1500, "rustc": 4400 * build, "supertuxkart": 1900 * game,
           "gnome-shell": 420, "thunderbird": 510}
    card = {"supertuxkart": 0.7 * game, "firefox": 0.02, "gnome-shell": 0.015}
    disk = {"rsync": 420 * copy, "rustc": 60 * build, "firefox": 0.4, "steam": 30 * download}
    for code, names, unit in (("cpu", cpu, 1), ("memory", ram, MB), ("gpu", card, 1),
                              ("disk", disk, MB)):
        best = sorted(names.items(), key=lambda item: -item[1])[:5]
        tops += [f"{at}\t{code}\t{value * unit:.5g}\t{name}" for name, value in best if value > 0]

out.mkdir(parents=True, exist_ok=True)
(out / "history.tsv").write_text("\n".join(rows) + "\n")
(out / "alerts.toml").write_text("".join(f"""[[alert]]
at = {start}.0
until = {end + 60}.0
ongoing = false
value = {value:.1f}

[alert.rule]
enabled = true
metric = "cpu_temperature"
below = false
threshold = {HOT}.0
duration_secs = 30
action = "notify"

""" for start, end, value in reversed(hot)))
(out / "processes.tsv").write_text("\n".join(tops) + "\n")
