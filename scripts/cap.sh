# cap.sh — sourced by scripts/t and scripts/b: the memory cap, the swap wait and the machine-wide build slot.
#
# A desktop's OOM daemon (systemd-oomd) ends the app cgroup with the most swap once memory and swap both pass its
# SwapUsedLimit (90 % by default). A build in the terminal's cgroup makes the terminal that app; in a scope of its own,
# with a memory and a swap cap, a build that outgrows the cap dies alone.

# cap_probe <name>: sets CAP to the systemd-run prefix for a capped scope (MemoryMax $1, MemorySwapMax $2), or to
# nothing where there is no systemd user manager. --expand-environment=no: systemd-run would otherwise expand $VAR
# in the command's own arguments. Inside a J4n box (J4N_BOXED, set by the box row) the user bus is hidden, so no scope
# can be made, and a build run without one shares the terminal's memory: there it returns 1 with the reason, unless
# J4N_UNCAPPED_OK=1 says to run uncapped anyway.
cap_probe() {
  CAP=()
  if command -v systemd-run >/dev/null 2>&1 &&
    systemd-run --user --scope -q --expand-environment=no true >/dev/null 2>&1; then
    CAP=(systemd-run --user --scope -q --expand-environment=no -p MemoryMax="$1" -p MemorySwapMax="$2")
    return 0
  fi
  if [ -n "${J4N_BOXED:-}" ] && [ "${J4N_UNCAPPED_OK:-}" != 1 ]; then
    echo "cap: inside the J4n box ${J4N_BOXED} no memory-capped scope can be made (the user bus is hidden there), and an uncapped build can take the terminal's memory; build outside the box, or set J4N_UNCAPPED_OK=1 to run it uncapped" >&2
    return 1
  fi
  return 0
}

# swap_wait <name>: a run does not start while swap is above J4N_T_SWAP_START percent (75 by default; 100 turns the
# wait off). The cap bounds a run's own memory, not the swap it pushes the desktop's apps into.
swap_wait() {
  local start="${J4N_T_SWAP_START:-75}" said=no pct
  while [ -r /proc/meminfo ]; do
    pct=$(awk '/^SwapTotal:/{t=$2} /^SwapFree:/{f=$2} END{print (t>0) ? int((t-f)*100/t) : 0}' /proc/meminfo)
    [ "$pct" -lt "$start" ] && return 0
    [ "$said" = no ] && echo "$1: swap at ${pct}% (a run starts below ${start}%, J4N_T_SWAP_START changes it), waiting" >&2
    said=yes
    sleep 10
  done
}

# take_slot <name> <home>: one build at a time on this machine (two from 12 GB of memory; J4N_T_SLOTS changes it),
# held on fd 9 by the calling shell until it exits. The command it runs must get `9>&-`, so a process left behind
# cannot keep the slot. Skipped when a wrapper above (the machine's `capped`) holds it: J4N_SLOT_HELD. The slot files
# stay in the real home's .cache whatever else a run uses, so a run in a box shares the machine's slots: where that
# folder is read-only (a box) an existing slot file is locked through a read-only descriptor, and a missing one makes
# it return 1 with the reason.
take_slot() {
  [ -z "${J4N_SLOT_HELD:-}" ] && command -v flock >/dev/null 2>&1 || return 0
  local dir="$2/.cache" mem_kb slots waited=no got i f ro=no
  if [ ! -d "$dir" ] && ! mkdir -p "$dir" 2>/dev/null; then ro=yes; fi
  [ -w "$dir" ] || ro=yes
  mem_kb=$(awk '/^MemTotal:/{print $2}' /proc/meminfo 2>/dev/null || echo 0)
  slots=${J4N_T_SLOTS:-$([ "${mem_kb:-0}" -lt 12000000 ] && echo 1 || echo 2)}
  if [ "$ro" = yes ]; then
    for i in $(seq 1 "$slots"); do
      [ -f "$dir/j4n-t.slot.$i" ] && continue
      echo "$1: $dir cannot be written (a box?) and has no build slot file j4n-t.slot.$i; run one build outside the box first, or build outside it" >&2
      return 1
    done
  fi
  while :; do
    got=no
    for i in $(seq 1 "$slots"); do
      f="$dir/j4n-t.slot.$i"
      if [ "$ro" = yes ]; then exec 9<"$f"; else exec 9>"$f"; fi
      if flock -n 9; then got=yes; break; fi
      exec 9>&-
    done
    [ "$got" = yes ] && return 0
    [ "$waited" = no ] && echo "$1: waiting for a build slot ($slots on this machine; J4N_T_SLOTS changes it)" >&2
    waited=yes
    sleep 3
  done
}
