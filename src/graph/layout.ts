import type { Run } from '../model'

// Each generation and each leaf occupies one 100 × 100 logical cell. The
// width adapts to the viewport, while height and the text size stay fixed.
export const rowHeight = 134
export const cardHeight = 110
export const cardWidth = 80

interface Point {
  run: Run
  depth: number
  lane: number
  children: Point[]
}

export function layout(runs: Run[], vertical: boolean) {
  const points: Point[] = runs.map(run => ({ run, depth: 50, lane: 0, children: [] }))
  const byKey = new Map(points.map(point => [point.run.key, point]))
  const pending: Point[] = []
  for (const point of points) {
    const parent = point.run.parent && byKey.get(point.run.parent)
    if (parent) parent.children.push(point)
    else pending.push(point)
  }

  const ordered: Point[] = []
  let leaves = 0
  let levels = 1
  pending.reverse()
  while (pending.length) {
    const point = pending.pop()!
    ordered.push(point)
    if (!point.children.length) point.lane = leaves++ * 100 + 50
    levels = Math.max(levels, (point.depth + 50) / 100)
    for (let i = point.children.length - 1; i >= 0; i--) {
      const child = point.children[i]!
      child.depth = point.depth + 100
      pending.push(child)
    }
  }

  // Center parents between their outer children, then swap axes for the
  // top-down layout. Only coordinates change, never the text or card size.
  const edges = []
  const half = vertical ? 50 * cardHeight / rowHeight : cardWidth / 2
  const pair = (depth: number, lane: number) => vertical ? `${lane} ${depth}` : `${depth} ${lane}`
  for (let i = ordered.length - 1; i >= 0; i--) {
    const point = ordered[i]!
    const { children, depth } = point
    if (!children.length) continue
    point.lane = (children[0]!.lane + children[children.length - 1]!.lane) / 2
    for (const child of children) {
      const start = pair(depth + half, point.lane)
      const middle = pair(depth + 51, point.lane) + ' ' + pair(child.depth - 51, child.lane)
      const end = pair(child.depth - half, child.lane)
      edges.push({ run: child.run, path: `M${start} C${middle} ${end}` })
    }
  }

  const order = ordered.map(({ run, depth, lane }) => vertical
    ? { run, x: lane, y: depth }
    : { run, x: depth, y: lane })
  const lanes = Math.max(1, leaves)
  return { order, edges, columns: vertical ? lanes : levels, rows: vertical ? levels : lanes }
}
