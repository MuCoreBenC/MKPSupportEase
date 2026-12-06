import { spawnSync } from 'node:child_process'

const target = 'src/app/glueLab/traceTypes.generated.ts'
const args = process.argv.slice(2)
const check = args.includes('--check')
const cargoArgs = ['run', '--quiet', '-p', 'mkpse-postprocess', '--bin', 'gen-trace-types', '--']

if (check) cargoArgs.push('--check')
cargoArgs.push(target)

const r = spawnSync('cargo', cargoArgs, { stdio: 'inherit' })
if (r.error) {
  console.error(r.error.message)
  process.exit(1)
}
process.exit(r.status ?? 1)
