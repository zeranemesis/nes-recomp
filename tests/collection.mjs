// node tests/collection.mjs <console.wasm> <folder of ROMs> <pictures> <report folder> [regular expression] [pictures explored first]
// Plays every ROM in a WebAssembly sandbox: crashes, blank screens, and any difference with the recompiled blocks.
import { Worker, isMainThread, parentPort, workerData } from 'node:worker_threads'
import { readFileSync, readdirSync, writeFileSync, mkdirSync } from 'node:fs'
import { availableParallelism } from 'node:os'
import { join } from 'node:path'

const W = 428, H = 240
const START = 8, A = 1, RIGHT = 128
const pad = (f, n) => f < n * 0.6 ? (f % 64 < 10 ? START : f % 64 > 31 && f % 64 < 36 ? A : 0) : RIGHT | (f % 50 < 20 ? A : 0) | (f % 300 < 10 ? START : 0)

if (isMainThread) {
  const [wasm, dir, pictures, out, filter = '', explore = 0] = process.argv.slice(2)
  mkdirSync(out, { recursive: true })
  const module = new WebAssembly.Module(readFileSync(wasm))
  const roms = readdirSync(dir).filter(f => /\.nes$/i.test(f) && new RegExp(filter, 'i').test(f))
  const results = []
  let next = 0
  const began = Date.now()
  // Two cores are left to the user.
  await Promise.all(Array.from({ length: Math.max(1, availableParallelism() - 2) }, () => new Promise(done => {
    const w = new Worker(new URL(import.meta.url), { workerData: { module, dir, pictures: +pictures, explore: +explore } })
    const feed = () => next < roms.length ? w.postMessage(roms[next++]) : (w.terminate(), done())
    w.on('message', r => {
      if (r.fb) writeFileSync(join(out, r.rom.replace(/\.nes$/i, '.raw')), r.fb)
      delete r.fb
      results.push(r)
      feed()
    })
    feed()
  })))
  results.sort((a, b) => a.rom < b.rom ? -1 : 1)
  writeFileSync(join(out, 'report.json'), JSON.stringify(results, null, 1))
  const tally = {}
  for (const r of results) (tally[r.state] ??= []).push(r)
  for (const [k, v] of Object.entries(tally)) console.log(`${k}: ${v.length}`)
  const total = [0, 1, 2, 3].map(k => results.reduce((s, r) => s + (r.share?.[k] ?? 0), 0)), all = total.reduce((a, b) => a + b, 0)
  console.log(`natif ${(total[0] / all * 100).toFixed(2)} %, interprete: pres d'un evenement ${(total[1] / all * 100).toFixed(2)} %, sans bloc ${(total[2] / all * 100).toFixed(2)} %, en RAM ${(total[3] / all * 100).toFixed(2)} %`)
  console.log(`${results.length} jeux en ${((Date.now() - began) / 1000).toFixed(0)} s`)
} else {
  const { module, dir, pictures, explore } = workerData
  parentPort.on('message', rom => {
    const data = readFileSync(join(dir, rom))
    const r = { rom, mapper: data[6] >> 4 | data[7] & 0xF0 }
    let x, f = 0
    const bytes = (p, n) => new Uint8Array(x.memory.buffer, p, n)
    // A game that shows nothing gets a second chance with idle buttons: some restart whenever Start is pressed.
    for (const press of [pad, () => 0]) try {
      x = new WebAssembly.Instance(module, {}).exports
      f = 0
      const at = x.rom(data.length)
      bytes(at, data.length).set(data)
      r.blocks = x.start(explore)
      if (r.blocks < 0) { r.state = 'refuse'; r.why = new TextDecoder().decode(bytes(x.error(), x.error_len())); return parentPort.postMessage(r) }
      let most = 0, loud = 0
      const seen = new Set()
      for (; f < pictures; f++) {
        // Mats, keyboards, guns: a key or a place every third of a second.
        const k = Math.floor(f / 20)
        r.device = x.touch(press !== pad || f % 20 > 11 ? 255 : k * 7 % 104, k * 53 % 428, k * 31 % 240, f % 20 < 6)
        const d = x.frame(press(f, pictures), true)
        if (d && r.differs === undefined) { r.differs = f; r.what = d }
        if (f % 30 === 29) {
          const fb = bytes(x.fb(), W * H)
          const colors = new Set(fb)
          let h = 0
          for (let i = 0; i < fb.length; i += 7) h = Math.imul(h ^ fb[i], 16777619)
          seen.add(h)
          if (colors.size >= most) { most = colors.size; r.fb = fb.slice() }
          if (new Int16Array(x.memory.buffer, x.pcm(), x.pcm_len()).some(s => Math.abs(s) > 300)) loud++
        }
      }
      r.share = [0, 1, 2, 3].map(x.share)
      r.colors = most; r.scenes = seen.size; r.loud = loud; r.pc = x.pc().toString(16)
      r.state = r.differs !== undefined ? 'different' : most < 2 ? 'vide' : seen.size < 2 ? 'fige' : 'ok'
      if (r.state !== 'vide' && r.state !== 'fige') break
    } catch (e) { r.state = 'panne'; r.why = `${e.message} (image ${f})`; break }
    parentPort.postMessage(r)
  })
}
