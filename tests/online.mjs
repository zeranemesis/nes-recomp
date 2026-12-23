// node tests/online.mjs <console.wasm> <folder of ROMs> <one ROM out of> [pictures] [regular expression]
// Two players on each game through three networks: both consoles, and the same buttons played in one go, must agree.
import { Worker, isMainThread, parentPort, workerData } from 'node:worker_threads'
import { readFileSync, readdirSync } from 'node:fs'
import { availableParallelism } from 'node:os'
import { join } from 'node:path'

// Packets lost out of 100, delay in pictures, irregularity.
const NETS = { local: [0, 0, 1], internet: [2, 2, 2], mauvais: [20, 5, 5] }
if (isMainThread) {
  const [wasm, dir, one, pictures = 1800, filter = ''] = process.argv.slice(2)
  const module = new WebAssembly.Module(readFileSync(wasm))
  const roms = readdirSync(dir).filter(f => /\.nes$/i.test(f) && new RegExp(filter, 'i').test(f)).filter((_, i) => i % one === 0)
  const all = []
  let next = 0
  await Promise.all(Array.from({ length: Math.max(1, availableParallelism() - 2) }, () => new Promise(done => {
    const w = new Worker(new URL(import.meta.url), { workerData: { module, dir, pictures: +pictures } })
    const feed = () => next < roms.length ? w.postMessage(roms[next++]) : (w.terminate(), done())
    w.on('message', r => { all.push(...r); feed() })
    feed()
  })))
  for (const net of Object.keys(NETS)) {
    const l = all.filter(r => r.net === net), good = l.filter(r => r.v?.[0] > 0), sum = k => good.reduce((s, r) => s + r.v[k], 0)
    console.log(`${net}: ${good.length} jeux d'accord sur ${l.length}, ${sum(1)} comparaisons, ${(sum(2) / sum(0) / 2).toFixed(2)} image(s) rejouee(s) par image, ${Math.max(...good.map(r => r.v[3]))} au plus, ${(sum(4) / sum(0) / 2 * 100).toFixed(2)} % d'attentes, ${Math.min(...good.map(r => r.v[0]))} images au moins`)
    for (const r of l) if (!(r.v?.[0] > 0)) console.log(`  ECHEC ${r.rom}: ${r.why ?? r.v}`)
  }
  process.exit(all.every(r => r.v?.[0] > 0) ? 0 : 1)
} else parentPort.on('message', rom => {
  const data = readFileSync(join(workerData.dir, rom)), out = []
  for (const [net, w] of Object.entries(NETS)) try {
    const x = new WebAssembly.Instance(workerData.module, {}).exports, at = x.rom(data.length)
    new Uint8Array(x.memory.buffer, at, data.length).set(data)
    // Refused files and special devices are not offered for two players.
    if (x.start(0) < 0 || x.touch(255, 0, 0, false) > 3) break
    const p = x.online(workerData.pictures, ...w)
    out.push({ rom, net, v: [...new Int32Array(x.memory.buffer, p, 5)] })
  } catch (e) { out.push({ rom, net, why: e.message }) }
  parentPort.postMessage(out)
})
