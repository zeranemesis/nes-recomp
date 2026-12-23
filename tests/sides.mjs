// node tests/sides.mjs <console.wasm> <folder of ROMs> <pictures> <report.json> <one game out of> [regular expression] [scout]
// Checks the 16:9 sides without knowing the games: what they show must still be there once the camera reaches it.
// With `scout`, also checks that the hidden console changes nothing in the original picture and in the sound.
// The same is measured between two places of the middle picture: sprites and animations also change there.
import { Worker, isMainThread, parentPort, workerData } from 'node:worker_threads'
import { readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { availableParallelism } from 'node:os'
const W = 428, L = 86, R = 342
if (isMainThread) {
  const [wasm, dir, pictures, out, one, filter = '', scout] = process.argv.slice(2), module = new WebAssembly.Module(readFileSync(wasm))
  const roms = readdirSync(dir).filter(f => /\.nes$/i.test(f) && new RegExp(filter, 'i').test(f)).filter((_, i) => i % one === 0), all = []; let next = 0
  await Promise.all(Array.from({ length: Math.max(1, availableParallelism() - 2) }, () => new Promise(done => {
    const w = new Worker(new URL(import.meta.url), { workerData: { module, dir, pictures: +pictures, scout } })
    const feed = () => next < roms.length ? w.postMessage(roms[next++]) : (w.terminate(), done())
    w.on('message', r => { all.push(r); writeFileSync(out, JSON.stringify(all)); feed() }); feed()
  })))
  const pct = (a, b) => b ? (a / b * 100).toFixed(1) : '-', seen = all.filter(r => r.side?.[0] >= 200)
  const sum = k => [0, 1, 2].map(i => seen.reduce((s, r) => s + r[k][i], 0)), s = sum('side'), m = sum('middle')
  console.log(`${all.length} games, ${seen.length} that scroll sideways enough, ${all.filter(r => r.why).length} failed, ${all.filter(r => r.changed).map(r => r.rom)} changed by the scout`)
  console.log(`sides: ${s[0]} tiles, ${pct(s[1], s[0])} % left empty, ${pct(s[2], s[0])} % wrong; middle: ${pct(m[1] + m[2], m[0])} % change by themselves`)
  const bad = r => (r.side[1] + r.side[2]) / r.side[0] - (r.middle[0] ? (r.middle[1] + r.middle[2]) / r.middle[0] : 0)
  for (const lim of [0.02, 0.05, 0.1, 0.25, 0.5]) console.log(`  games over ${lim * 100} %: ${seen.filter(r => bad(r) > lim).length}`)
  for (const r of seen.sort((a, b) => bad(b) - bad(a)).slice(0, 40)) console.log(`${(bad(r) * 100).toFixed(1)} % ${r.rom}: ${r.side} / middle ${r.middle} / pictures ${r.when}`)
} else parentPort.on('message', rom => {
  const r = { rom, side: [0, 0, 0], middle: [0, 0, 0], when: [] }
  try {
    const data = readFileSync(workerData.dir + '/' + rom), open = () => {
      const x = new WebAssembly.Instance(workerData.module, {}).exports, at = x.rom(data.length)
      new Uint8Array(x.memory.buffer, at, data.length).set(data)
      return x.start(0) < 0 ? null : x
    }
    const x = open(); let alone = null
    if (!x) return parentPort.postMessage({ rom, refused: true })
    if (workerData.scout) { x.scout(); alone = open(); r.changed = 0 }
    let d = 7, held = 0; const before = new Uint8Array(W * 240), cam = new Int32Array(30), kept = Array.from({ length: 30 }, () => new Map())
    for (let f = 0; f < workerData.pictures; f++) {
      if (f % 16 === 0) { d ^= d << 13; d ^= d >>> 17; d ^= d << 5; d >>>= 0
        const k = d % 32, go = [128, 128, 128, 128, 16, 32, 64, 128][d >>> 8 & 7]
        held = k < (f < 3600 ? 6 : 1) ? 8 : k === 31 ? 4 : go | (d >>> 12 & 3) }
      const pad = f % 8 < 4 ? held : held & ~(d >>> 16 & 3)
      x.frame(pad, false)
      const p = new Uint8Array(x.memory.buffer, x.fb(), W * 240)
      if (alone) {
        alone.frame(pad, false)
        const q = Buffer.from(alone.memory.buffer, alone.fb(), W * 240), s = c => Buffer.from(c.memory.buffer, c.pcm(), c.pcm_len() * 2)
        let same = s(x).equals(s(alone))
        for (let y = 0; same && y < 240; y++) same = q.compare(p, y * W + L + 8, y * W + R, y * W + L + 8, y * W + R) === 0 // the 8 first pixels are often masked, and filled in 16:9
        if (!same) r.changed++
      }
      for (let band = 1; band < 29; band++) {
        // The move of these 8 lines since the last picture: unknown if they are plain, or changed altogether.
        const miss = s => { let n = 0; for (const y of [band * 8 + 1, band * 8 + 5]) { const o = y * W; for (let c = L + 8; c < R - 8; c += 3) n += p[o + c] !== before[o + c + s] } return n }
        let best = 0, least = miss(0), tie = false
        if (least) for (let s = 1; s <= 8; s++) for (const t of [s, -s]) { const n = miss(t); if (n < least) { least = n; best = t; tie = false } else if (n === least) tie = true }
        const map = kept[band]
        if (least > 48 || tie && least) { map.clear(); continue }
        if (!best) continue
        cam[band] += best
        // The tiles on their way in, by their place in the level: seen on the side, then in the middle.
        const block = c => { const b = new Uint8Array(64); for (let v = 0; v < 8; v++) b.set(p.subarray((band * 8 + v) * W + c, (band * 8 + v) * W + c + 8), v * 8); return b }
        for (let tile = Math.ceil(cam[band] / 8); tile * 8 + 8 <= cam[band] + W; tile++) {
          const c = tile * 8 - cam[band], from = best > 0 ? c : W - 8 - c // measured from the side things leave by
          const was = map.get(tile)
          // Halfway to the edge: what counts is what the player has the time to see.
          if (from >= R + 40 && from < R + 76) map.set(tile, { side: block(c), f })
          else if (from >= 292 && from < 320 && was?.side) {
            const now = block(c), n = now.reduce((n, v, k) => n + (v !== was.side[k]), 0)
            r.side[0]++
            if (n > 16) { const empty = was.side.every(v => v === was.side[0]); r.side[empty ? 1 : 2]++; if (r.when.length < 6 && (!r.when.length || f > r.when.at(-1)[1] + 200)) r.when.push([was.f, f, band, best]) }
            map.set(tile, { middle: now })
          } else if (from >= 220 && from < 250 && was?.middle) {
            const now = block(c), n = now.reduce((n, v, k) => n + (v !== was.middle[k]), 0)
            r.middle[0]++; if (n > 16) r.middle[2]++
            map.delete(tile)
          }
        }
        if (map.size > 400) map.clear()
      }
      before.set(p)
    }
  } catch (e) { r.why = e.message }
  parentPort.postMessage(r)
})
