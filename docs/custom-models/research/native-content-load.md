# Native content-pack load path (own unsigned pack, in-mod register)

Research log for loading our OWN content pack through the game's native content system, from inside the
mod, without a valid signature. All addresses are RVAs (image base 0x140000000). Proven in game.

## Summary / milestone

The mod can register its own pack into the game's native content manager and the game accepts it — no
signature, no crash. Verified: the content manager's entry count grew by one and the dispatcher returned
success when the mod called it with our pack.

This replaces the earlier copy+repoint approach (which crashed in physical placement / the pager): instead
of repointing a resource's file handle, we drive the native content-register path and mount our archive
unsigned.

## How packs are enumerated (why a drop-in file is not enough)

Packs live as `pack/<name>/<name>.rpf`. Dropping a new pack folder there is NOT picked up: enumeration is
data-driven (a master manifest archive at the content root lists the packs), not a directory scan. Pack
names are not strings in the executable. So the passive "drop a pack on disk" route does not work; we
register actively instead.

## The content-pack dispatcher

`DISPATCH 0x2759E60(rcx = content-manager singleton, rdx = "<name>:/" pack path, r8d = fileType 0..3,
r9 / stack arg5 / stack arg6 = optional)`.

- 6-arg ABI: args 5 and 6 arrive on the stack ([rsp+0x390] -> r12, [rsp+0x398] -> rdi after the prologue
  pushes 8 regs + `sub rsp,0x328`). A stand-in hook MUST forward all six or it corrupts them.
- `cmp r8d,3 / ja` bails if fileType > 3. Jump table at the handler selects per fileType; fileType 0 and 2
  share branch `0x2759FDB`; 1 and 3 share `0x2759EAC`. Every pack observed at boot used fileType 0.
- The rcx content-manager is a singleton (same address for every dispatch in a run). A hook can stash it
  from the first native dispatch and reuse it for an active call.

### fileType-0 branch (0x2759FDB)

1. `0x58D3380 -> 0x1BEBA30(path)`: builds `<path>version.txt`; absent -> returns true (gate passes).
2. Builds `<path>/setup2.xml`; `0x56EB10(registry, setup2Path, global)` checks the path RESOLVES. If the
   pack is not mounted under its `name:/` prefix this fails and the dispatcher returns 0 (no crash).
3. `0x186E780(manager, path, 0)` is an "already registered?" lookup: true -> return 0 (no-op); false ->
   the heavy register path (`0x275A1F0` / `0x1A23760`) ADDS the pack and returns 1.

Optional args: the heavy path null-checks the flags pointer (arg4/r9 -> r13) and the two-string pointer
(arg5 -> r12), and tolerates a null string source (arg6 -> rdi) in the `0x79E350` string ctor. So calling
with r9 = arg5 = arg6 = 0 is the minimal safe call; native packs were seen passing arg6 = 0 too.

## Mounting the pack so its prefix resolves

The content check (step 2) needs `<name>:/setup2.xml` to resolve through the device/path layer. Two
registrations exist and are distinct:

- Streaming device table (`0x98D4B30`), keyed by device number (file id = device<<16 | low16). The
  archive-open helper fills this.
- Path-prefix mount table (`0x78F5EC0`), keyed by a `name:/` prefix, via `DEVICE_MOUNT_AS 0x1FB2210`.
  This is what the content check consults.

A bare archive open registers only the first. To make `name:/setup2.xml` resolve, the pack must be on the
prefix mount table. The proven, safe way is the launcher's folder-device mount (`DEVICE_MOUNT_AS` on a
relative-folder device): mount a folder holding loose `setup2.xml` + `content.xml` as `name:/`. A single
`.rpf` on the prefix needs `DEVICE_MOUNT_AS` on the built packfile object (device+0x58, not the small open
handle); that is the remaining step toward a one-file shareable pack.

Unsigned mount (Phase 1, proven): the archive-open helper with its 3rd arg = 0 skips the magic/signature
check, so an archive of ours with a plain (unenciphered) table mounts.

## setup2.xml authoring schema (extracted from a real pack, offline)

A pack `.rpf` holds `setup2.xml` + `content.xml` + changeset `.meta` files + assets.

- `setup2.xml` (`<SSetupData>`): `deviceName`, `datFile` (= content.xml), `nameHash`, `type`
  (EXTRACONTENT_LEVEL_PACK), `order`, and `contentChangeSetGroups` -> GROUP_DEFAULT -> changeset ids.
- `content.xml` (`<CDataFileMgr__ContentDef>`): `includedChangesets` -> `$(root)/changesets/<name>.meta`.
- changeset `.meta` (`<CDataFileMgr__ContentChangeSetDef>`): a `filesToEnable`/`fileList` of items with
  `<filename>$(target)/...</filename>`, `<fileType>` (RPF_FILE, TILED_TEXTURE_FILE, ...), `<flags>` and
  `<contents>`. `$(target)` = `deviceName:/`, `$(root)` = pack root.

An empty changeset group registers the pack but loads nothing — useful to prove registration in isolation.

## Status

- Active register: PROVEN (count grows, dispatcher returns success, no crash). Signature not required.
- Loose-folder prefix mount: PROVEN via the folder-device mount.
- Remaining: (a) mount a single `.rpf` on the prefix (packfile `DEVICE_MOUNT_AS`); (b) a non-empty
  changeset with a real asset to confirm end-to-end in-world load; (c) auto-register at the right boot
  moment so it behaves like a native pack.
