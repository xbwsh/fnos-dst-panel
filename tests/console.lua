-- Run from project root under Lua 5.1, with the path to DST's strict.lua.
rawset(_G, 'jit', nil)
dofile(assert(arg[1]))
TheWorld={state={cycles=9,season='winter',phase='night'}}
TheNet={IsServerPaused=function()return false end}
AllPlayers={{userid='KU_Test',name='松',prefab='wilson'}}
NumEnts=1234
GetTime=function()return 4 end
TheSim={GetRealTime=function()return 5000 end}
local function probe(j,failed)
    rawset(_G,'jit',j)
    local lines={}
    local original=print
    print=function(msg) lines[#lines+1]=msg end
    for line in io.lines('crates/daemon/src/rooms/runtime/probe.lua') do
        assert(loadstring((line:gsub('@KEY@','DSTP_test:'))))()
    end
    print=original
    local report=table.concat(lines,';')
    assert(report:find('DSTP_test:R',1,true),report)
    assert(report:find('DSTP_test:W|9|winter|night|1234',1,true),report)
    assert(report:find(failed and 'DSTP_test:X' or 'DSTP_test:T|4|5000||1',1,true),report)
    assert(report:find('DSTP_test:B;DSTP_test:KU_Test|e69dbe|77696c736f6e;DSTP_test:E',1,true),report)
    return report
end
assert(not probe(nil):find('V|',1,true))
GetTimeReal=function()return 5000 end
for _,value in ipairs({false,true}) do
    assert(probe({version='LuaJIT 2.1',status=function()return value end}):find('V|LuaJIT 2.1|'..tostring(value),1,true))
end
assert(probe({version='LuaJIT 2.1',status=function() error('unavailable') end}):find('V|LuaJIT 2.1|?',1,true))
GameInjector={DS_LUAJIT_get_vm_type_name=function(nextVm)assert(nextVm==0);return 'jit' end}
ModManager={GetMod=function(_,name)
    assert(name=='luajit')
    return {jit={version='LuaJIT 2.1',status=function() return true end}}
end}
local private=probe(nil)
assert(private:find('VM|jit',1,true) and private:find('V|LuaJIT 2.1|true',1,true))
assert(rawget(_G,'jit')==nil)
GetTimeReal=function()error('clock unavailable')end
TheNet.IsServerPaused=function()return true end
assert(probe(nil,true):find('DSTP_test:P',1,true))
print('Strict console OK: hidden, off, on, unavailable, private mod, current VM')
