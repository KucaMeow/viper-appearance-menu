# Guard-page trace inside the mod

`trace.rs` is the research module that was built into test versions of the mod. It is not part of the released mod source.

- `watch(&[(address, length)])` guards the pages of these ranges. Each access is noted with the instruction (RVA), the offset, eight code addresses found on the stack and the registers rbx, rsi, rdi, r12-r15, rcx; then the instruction runs one step and the page is guarded again. Any single-step exception is taken as ours (several threads can step at once).
- `watch_infos(model_id)` detours RVA 0x278F750 and guards the gathered piece info whose model id matches.
- In the test builds, the main menu's "Test pieces" read `trace.txt` from the mod folder ("address length" in hex per line), called `watch`, logged the notes for 20 seconds and then called `stop`.
- Lines `- rva` in `trace.txt` name instructions whose accesses are left out (`ignore`), for lists the game reads every frame. Only the first page of each range is guarded, and the note ring holds 256 entries, so busy readers drown the rest unless ignored.
- The research scripts (`mktrace.py`, `mktrace2.py`) wrote `trace.txt` for the running game.

Careful: guarding pages the game writes all the time is slow, and memory experiments can end up in the game's autosave.
