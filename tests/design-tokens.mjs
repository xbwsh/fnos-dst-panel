import {readFileSync,readdirSync} from 'node:fs'
import {fileURLToPath} from 'node:url'
import {join} from 'node:path'
import assert from 'node:assert/strict'

const root=fileURLToPath(new URL('../frontend/src/',import.meta.url))
const read=file=>readFileSync(join(root,file),'utf8')
const tokens=new Set([...read('tokens.css').matchAll(/(--dst-radius-[\w-]+)\s*:/g)].map(m=>m[1]))
assert.ok(tokens.size,'Missing radius tokens')
function check(source,file){
  const failures=[]
  if(file.endsWith('.vue'))assert.doesNotMatch(source,/<select[\s>]/i,file+' 请统一使用 Naive UI NSelect')
  const code=source.replace(/\/\*[\s\S]*?\*\//g,m=>m.replace(/[^\n]/g,' '))
  const fail=m=>failures.push(file+':'+code.slice(0,m.index).split('\n').length+' '+m[0].trim())
  for(const m of code.matchAll(/\b(?:border(?:-[\w-]+)?-radius|border\w*Radius\w*)['"]?\s*[:=]\s*['"]?([^;,'"}\n]+)/gi)){
    const token=m[1].trim().match(/^var\((--dst-radius-[\w-]+)\)$/)?.[1]
    if(!tokens.has(token))fail(m)
  }
  assert.doesNotMatch(code,/\b(?:alert|confirm|prompt)\s*\(/,file+' 请使用 PanelConfirm 或页内提示')
  for(const m of code.matchAll(/--dst-radius-[\w-]+\s*:/g))fail(m)
  // Host window classList.contains('!rounded-none') only reads fnOS state.
  for(const m of code.matchAll(/(?<![\w-])rounded(?:-[\w[\].%/-]+)?(?=[\s'"!`}]|$)/g)){
    if(code.slice(0,m.index).endsWith("classList.contains('!")&&m[0]==='rounded-none')continue
    fail(m)
  }
  return failures
}
for(const sample of ['border-radius:7px','borderTopLeftRadius: "4px"','border-radius:var(--dst-radius-typo)','class="md:rounded-lg"','--dst-radius-control: 5px']){
  assert.ok(check(sample,'fixture').length,sample)
}
assert.deepEqual(check('border-radius:var(--dst-radius-group)','fixture'),[])
const errors=readdirSync(root,{recursive:true}).filter(f=>f!=='tokens.css'&&/\.(css|html|vue|[jt]sx?)$/.test(f))
  .flatMap(file=>check(read(file),file))
if(errors.length)throw Error('请使用 tokens.css 中的圆角令牌，参见 docs/Design.md\n'+errors.join('\n'))
console.log('Radius tokens OK')
