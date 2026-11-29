// Hand a process name over to the process manager: it opens on "Processes" filtered by that name.
// A freshly created window reads localStorage on mount; an already open one gets the event.
import { invoke } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";

export const HANDED_FILTER = "htop-filter";

/** Read and clear a pending filter (Htop's initial query). */
export function takeHandedFilter(): string | null {
  const v = localStorage.getItem(HANDED_FILTER);
  localStorage.removeItem(HANDED_FILTER);
  return v;
}

/** Open the process manager filtered by `name` (from a "Using the processor" row and the like). */
export function showProcessInManager(name: string) {
  localStorage.setItem(HANDED_FILTER, name);
  emit(HANDED_FILTER, name).catch(() => {});
  invoke("open_window", { name: "htop", by: "processes" }).catch(() => {});
}
