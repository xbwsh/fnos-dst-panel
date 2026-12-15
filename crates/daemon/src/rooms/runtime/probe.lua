local k='@KEY@' local w=rawget(_G,'TheWorld') if w and w.state then print(k..'R') end
local k='@KEY@' local g=rawget(_G,'GameInjector') local f=g and g.DS_LUAJIT_get_vm_type_name if f then print(k..'VM|'..f(0))end
local k='@KEY@' local j=rawget(_G,'jit') if type(j)=='table' and j.version then local ok,v=pcall(j.status) print(k..'V|'..j.version..'|'..(ok and tostring(v) or '?')) end
local k='@KEY@' local m=rawget(_G,'ModManager') m=m and m:GetMod('luajit') local j=m and rawget(m,'jit') if j and j.version then local o,v=pcall(j.status) print(k..'V|'..j.version..'|'..(o and tostring(v)or'?'))end
local k='@KEY@' local s=TheWorld and TheWorld.state if s then print(k..'W|'..(s.cycles or -1)..'|'..(s.season or '-')..'|'..(s.phase or '-')..'|'..tostring(rawget(_G,'NumEnts'))) end
local k='@KEY@' if rawget(_G,'TheNet') and TheNet.IsServerPaused and TheNet:IsServerPaused() then print(k..'P') end
local k='@KEY@' local ok,v=pcall(function() return GetTime()..'|'..('%.0f'):format(rawget(_G,'GetTimeReal') and GetTimeReal() or TheSim:GetRealTime())..'||'..#AllPlayers end) print(k..(ok and 'T|'..v or 'X'))
local k='@KEY@' local function h(s)return s:gsub('.',function(c)return('%02x'):format(c:byte())end)end print(k..'B') for _,p in ipairs(AllPlayers)do print(k..p.userid..'|'..h(p.name)..'|'..h(p.prefab))end print(k..'E')
