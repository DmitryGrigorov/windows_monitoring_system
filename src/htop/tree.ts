import type { ProcRow } from "../types";

export interface VisibleRow {
  row: ProcRow;
  depth: number;
  hasChildren: boolean;
  expanded: boolean;
  /** For each ancestor depth: does a vertical guide continue below this row? */
  guides: boolean[];
  last: boolean;
  match: boolean;
}

export type Comparator = (a: ProcRow, b: ProcRow) => number;

/**
 * Build the flat or tree (htop F5) projection of the process table.
 * In tree mode a filter keeps matches *and their ancestors* so the branch
 * context stays visible; siblings are sorted by the active comparator.
 */
export function project(rows: ProcRow[], opts: { tree: boolean; cmp: Comparator; matches: (r: ProcRow) => boolean; filtering: boolean; collapsed: Set<number> }): VisibleRow[] {
  const { tree, cmp, matches, filtering, collapsed } = opts;
  if (!tree) {
    return rows
      .filter((r) => !filtering || matches(r))
      .sort(cmp)
      .map((row) => ({ row, depth: 0, hasChildren: false, expanded: false, guides: [], last: false, match: matches(row) }));
  }
  const byPid = new Map(rows.map((r) => [r.pid, r]));
  const children = new Map<number, ProcRow[]>();
  const roots: ProcRow[] = [];
  for (const r of rows) {
    if (r.ppid != null && byPid.has(r.ppid) && r.ppid !== r.pid) {
      const list = children.get(r.ppid) ?? [];
      list.push(r);
      children.set(r.ppid, list);
    } else roots.push(r);
  }
  // Which nodes survive the filter (match or have a matching descendant).
  const keep = new Map<number, boolean>();
  const visit = (r: ProcRow, seen: Set<number>): boolean => {
    if (keep.has(r.pid)) return keep.get(r.pid)!;
    if (seen.has(r.pid)) return false;
    seen.add(r.pid);
    let k = !filtering || matches(r);
    for (const c of children.get(r.pid) ?? []) if (visit(c, seen)) k = true;
    keep.set(r.pid, k);
    return k;
  };
  roots.forEach((r) => visit(r, new Set()));

  const out: VisibleRow[] = [];
  const walk = (list: ProcRow[], depth: number, guides: boolean[]) => {
    const vis = list.filter((r) => keep.get(r.pid)).sort(cmp);
    vis.forEach((r, i) => {
      const kids = (children.get(r.pid) ?? []).filter((c) => keep.get(c.pid));
      const last = i === vis.length - 1;
      // While filtering, branches are always expanded so matches are visible.
      const expanded = filtering || !collapsed.has(r.pid);
      out.push({ row: r, depth, hasChildren: kids.length > 0, expanded, guides, last, match: matches(r) });
      if (kids.length && expanded) walk(kids, depth + 1, [...guides, !last]);
    });
  };
  walk(roots, 0, []);
  return out;
}

/** All descendants (pids) of `pid` in `rows`. */
export function descendants(rows: ProcRow[], pid: number): number[] {
  const kids = new Map<number, number[]>();
  for (const r of rows) if (r.ppid != null) kids.set(r.ppid, [...(kids.get(r.ppid) ?? []), r.pid]);
  const out: number[] = [];
  const stack = [...(kids.get(pid) ?? [])];
  const seen = new Set<number>();
  while (stack.length) {
    const p = stack.pop()!;
    if (seen.has(p)) continue;
    seen.add(p);
    out.push(p);
    stack.push(...(kids.get(p) ?? []));
  }
  return out;
}
