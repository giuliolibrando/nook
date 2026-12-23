import type { CustomLayoutNode } from "./types";

let nodeSeq = 1;

function nextId(prefix: string): string {
  nodeSeq += 1;
  return `${prefix}-${Date.now().toString(36)}-${nodeSeq}`;
}

export function createDefaultCustomLayout(): CustomLayoutNode {
  return { type: "pane", id: "pane-root-1" };
}

export function collectPaneIds(node: CustomLayoutNode): string[] {
  if (node.type === "pane") return [node.id];
  return [...collectPaneIds(node.first), ...collectPaneIds(node.second)];
}

export function countCustomPanes(node: CustomLayoutNode): number {
  if (node.type === "pane") return 1;
  return countCustomPanes(node.first) + countCustomPanes(node.second);
}

/** Snaps a split percentage to clean 5% increments clamped within 15%..85%. */
export function snapSplitRatio(rawPct: number): number {
  const snapped = Math.round(rawPct / 5) * 5;
  return Math.max(15, Math.min(85, snapped));
}

export function splitPaneNode(
  root: CustomLayoutNode,
  targetPaneId: string,
  direction: "horizontal" | "vertical",
): { next: CustomLayoutNode; newPaneId: string } {
  const newPaneId = nextId("pane");
  const splitId = nextId("split");

  const walk = (node: CustomLayoutNode): CustomLayoutNode => {
    if (node.type === "pane") {
      if (node.id !== targetPaneId) return node;
      return {
        type: "split",
        id: splitId,
        direction,
        ratio: 50,
        first: node,
        second: { type: "pane", id: newPaneId },
      };
    }
    const nextFirst = walk(node.first);
    const nextSecond = walk(node.second);
    if (nextFirst === node.first && nextSecond === node.second) return node;
    return { ...node, first: nextFirst, second: nextSecond };
  };

  return { next: walk(root), newPaneId };
}

export function deletePaneNode(
  root: CustomLayoutNode,
  targetPaneId: string,
): CustomLayoutNode {
  if (root.type === "pane") return root;

  const walk = (node: CustomLayoutNode): CustomLayoutNode | null => {
    if (node.type === "pane") {
      return node.id === targetPaneId ? null : node;
    }
    const nextFirst = walk(node.first);
    const nextSecond = walk(node.second);
    if (nextFirst === null) return nextSecond;
    if (nextSecond === null) return nextFirst;
    if (nextFirst === node.first && nextSecond === node.second) return node;
    return { ...node, first: nextFirst, second: nextSecond };
  };

  return walk(root) ?? createDefaultCustomLayout();
}

export function resizeSplitNode(
  root: CustomLayoutNode,
  splitId: string,
  rawPct: number,
): CustomLayoutNode {
  const ratio = snapSplitRatio(rawPct);
  const walk = (node: CustomLayoutNode): CustomLayoutNode => {
    if (node.type === "pane") return node;
    if (node.id === splitId) {
      return node.ratio === ratio ? node : { ...node, ratio };
    }
    const nextFirst = walk(node.first);
    const nextSecond = walk(node.second);
    if (nextFirst === node.first && nextSecond === node.second) return node;
    return { ...node, first: nextFirst, second: nextSecond };
  };
  return walk(root);
}

export function isValidCustomLayout(raw: unknown): raw is CustomLayoutNode {
  if (!raw || typeof raw !== "object") return false;
  const obj = raw as Record<string, unknown>;
  if (obj.type === "pane") {
    return typeof obj.id === "string" && obj.id.length > 0;
  }
  if (obj.type === "split") {
    return (
      typeof obj.id === "string" &&
      (obj.direction === "horizontal" || obj.direction === "vertical") &&
      typeof obj.ratio === "number" &&
      isValidCustomLayout(obj.first) &&
      isValidCustomLayout(obj.second)
    );
  }
  return false;
}
