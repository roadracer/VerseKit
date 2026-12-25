#!/usr/bin/env python3
"""Makes `kit.json`: which model (`*.holo`) the figure shows for everything worn or carried, and where it hangs.

    python3 tools/holo/kit.py --worn <wardrobe.tsv> --pilot <folder> --out <folder of the .holo files> \\
        [--vehicles <vehicles.tsv>]

`wardrobe.tsv` comes from `cargo run --release -p versekit-gamedata --example wardrobe -- <Data.p4k> <file>
<vehicles.tsv>`, as does the list of the ships and ground vehicles. The folder of the pilot holds the glTF files
(`items/`, `guns/`) and the places the backpack, the weapons and the helmet at the belt hang at (`backpack_at.json`,
`gear_at.json`, `hook_at.json`). Like the models the table is no part of this repository.
"""
import argparse
import json
import pathlib
import re
import struct

SLOTS = {
    "Char_Armor_Undersuit": "suit", "Char_Armor_Torso": "torso", "Char_Armor_Arms": "arms", "Char_Armor_Legs": "legs",
    "Char_Armor_Helmet": "helmet", "Char_Armor_Backpack": "backpack", "WeaponPersonal": "weapon", "Gadget": "weapon",
}
# No model of their own: the nearest one of the same maker.
INSTEAD = {
    "clda_env_heavy_backpack": "clda_utility_heavy_backpack_01",
    "outlaw_legacy_armor_heavy_arms_01": "m_outlaw_legacy_heavy_armor_arms_02",
    "outlaw_legacy_armor_heavy_legs_01": "m_outlaw_legacy_heavy_armor_legs_02",
}
# The series a ship belongs to where no model is called like it.
SERIES = {
    "aegs_avenger": "aegs_avenger_stalker", "aegs_idris_p": "aegs_idris_p_fw_25", "anvl_hornet_f7a": "anvl_hornet_f7a_mk1",
    "anvl_hornet_f7c_mk2": "anvl_hornet_f7cm_mk2", "anvl_hornet_f7cr_mk2": "anvl_hornet_f7cm_mk2",
    "anvl_hornet_f7cs_mk2": "anvl_hornet_f7cm_mk2", "anvl_hornet_f7_mk2": "anvl_hornet_f7cm_mk2",
    "anvl_hornet": "anvl_hornet_f7c", "cnou_mustang": "cnou_mustang_beta", "crus_spirit": "crus_spirit_a1",
    "crus_starfighter": "crus_starfighter_ion", "crus_starlifter": "crus_starlifter_a2",
    "rsi_apollo": "rsi_apollo_triage", "rsi_aurora": "rsi_aurora_gs_cl",
    "rsi_constellation_phoenix": "rsi_constellation_phoenix_gs", "rsi_ursa_medivac": "rsi_ursa_medivac_stealth",
    "rsi_zeus": "rsi_zeus_cl",
}
# Ships and suits with a model of their own that the list of the vehicles leaves out.
UNLISTED = ("aegs_hammerhead", "argo_atls", "argo_atls_geo", "argo_atls_ikti")
WEAPONS = {"2": "wep_stocked_attach_2_override", "3": "wep_stocked_attach_3_override",
           "side": "wep_sidearm_attach_override"}


def extras(path, name):
    """The notes `name` on the nodes of a glb."""
    data = path.read_bytes()
    head = json.loads(data[20:20 + struct.unpack_from("<I", data, 12)[0]])
    return next((n["extras"][name] for n in head["nodes"] if name in n.get("extras", {})), None)


def chosen(slot, cls, models):
    """The model of a class: a helmet is no whole suit, and a number of the model that the class carries counts."""
    numbers = re.findall(r"\d\d", cls)

    def worth(at):
        name = models[at]
        own = re.findall(r"_(\d\d)", name)
        return (slot != "helmet" or "helmet" in name, "_hair" not in name, own[:1] == numbers[:1], -at)
    return models[max(range(len(models)), key=worth)] if models else None


def ships(lines, real):
    """The model of each vehicle: the one called like it or its series, else like what the game built it after."""
    found, bare = {name: real[name] for name in UNLISTED if name in real}, []

    def like(name):
        words = name.lower().split("_")
        starts = ("_".join(words[:end]) for end in range(len(words), 1, -1))
        return next((real.get(start) or SERIES.get(start) for start in starts if start in real or start in SERIES), None)
    for line in lines:
        cls, after, *_ = line.split("\t")
        if model := like(cls) or like(after):
            found[cls.lower()] = model
        else:
            bare.append(cls)
    return found, bare


def main():
    asked = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ("worn", "pilot", "out"):
        asked.add_argument(f"--{name}", required=True, type=pathlib.Path)
    asked.add_argument("--vehicles", type=pathlib.Path)
    asked = asked.parse_args()
    real = {path.stem.lower(): path.stem for path in asked.out.glob("*.holo")}
    worn, bare = {}, []
    for line in asked.worn.read_text().splitlines():
        cls, kind, _, models = line.split("\t")
        slot = SLOTS.get(kind)
        if not slot or cls.startswith(("sw_", "vanduul_", "vlk_")) or "TEMPLATE" in cls:
            continue
        model = chosen(slot, cls, [m for m in models.split() if m in real])
        model = model or next((other for start, other in INSTEAD.items() if cls.startswith(start)), None)
        if model:
            worn[cls.lower()] = [slot, real[model]]
        else:
            bare.append(cls)
    places = {name: json.loads((asked.pilot / f"{name}.json").read_text())
              for name in ("backpack_at", "gear_at", "hook_at")}
    gear = {model: {short: at[long] for short, long in WEAPONS.items() if long in at}
            for model, at in places["gear_at"].items()}
    on_pack, right = {}, {}
    for path in (asked.pilot / "items").glob("*backpack*.glb"):
        at = extras(path, "gear") or {}
        on_pack[path.stem] = {short: at[long] for short, long in WEAPONS.items() if long in at}
    for path in (asked.pilot / "guns").glob("*.glb"):
        if turn := extras(path, "right"):
            right[path.stem] = turn
    table = {"worn": worn, "backpack_at": places["backpack_at"], "gear_at": gear, "hook_at": places["hook_at"],
             "on_backpack": on_pack, "right": right}
    if asked.vehicles:
        table["ships"], alone = ships(asked.vehicles.read_text().splitlines(), real)
        print(len(table["ships"]), "vehicles with a model, without:", ", ".join(alone))
    (asked.out / "kit.json").write_text(json.dumps(table, separators=(",", ":"), sort_keys=True))
    print(len(worn), "with a model, without:", ", ".join(bare))


if __name__ == "__main__":
    main()
