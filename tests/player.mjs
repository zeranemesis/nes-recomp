// A player pressing at random, repeatable: the pad for each picture in turn.
// Start, Select and one press out of four come between two moments with nothing held: many games ignore the rest.
export function player(seed) {
  let d = seed, held = 0, tap = true
  return f => {
    const t = f % 16
    if (t === 0) { d ^= d << 13; d ^= d >>> 17; d ^= d << 5; d >>>= 0
      const k = d % 32, go = [128, 128, 128, 128, 16, 32, 64, 128][d >>> 8 & 7], start = k < (f < 3600 ? 6 : 1), quiet = (d >>> 20 & 3) === 0
      tap = start || k === 31 || quiet
      held = start ? 8 : k === 31 ? 4 : quiet ? [1, 2, go, go][d >>> 22 & 3] : go | d >>> 12 & 3 }
    // A and B in bursts half of the time, to shoot and to pass the texts.
    return tap ? (t > 2 && t < 12 ? held : 0) : f % 8 < 4 ? held : held & ~(d >>> 16 & 3)
  }
}
// Two players, the second one in the upper byte.
export function players(seed) { const a = player(seed), b = player(seed * 31 + 5); return f => a(f) | b(f) << 8 }
// What `touch` presses: on a mat, two feet down then a run; the keys of a keyboard one by one the other half of the time.
export function key(f) {
  if (f % 1200 >= 600) return f % 20 > 11 ? 255 : (f / 20 | 0) * 7 % 104
  const [a, b] = [[5, 6], [6, 7], [1, 2], [9, 10]][(f / 1200 | 0) % 4]
  return f % 600 < 200 ? (1 << a | 1 << b) << 8 : f % 8 < 4 ? a : b
}
