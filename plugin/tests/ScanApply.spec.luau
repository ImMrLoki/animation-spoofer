-- Scanner + Applier on real Roblox instances (Lune's roblox library), with
-- fake ChangeHistoryService / script-editor calls.
local roblox = require("@lune/roblox")
local T = require("./T")
local Scanner = require("../src/Core/Scanner")
local Applier = require("../src/Core/Applier")

local Instance = roblox.Instance
local cases, test = T.suite()

local function makePlace()
	local game = Instance.new("DataModel")
	local ws = game:GetService("Workspace")
	local rs = game:GetService("ReplicatedStorage")

	local rig = Instance.new("Model")
	rig.Name = "Rig"
	rig.Parent = ws
	local punch = Instance.new("Animation")
	punch.Name = "Punch"
	punch.AnimationId = "rbxassetid://1111111"
	punch.Parent = rig
	local kick = Instance.new("Animation")
	kick.AnimationId = "http://www.roblox.com/asset/?id=2222222"
	kick.Parent = rig
	local empty = Instance.new("Animation")
	empty.AnimationId = ""
	empty.Parent = rig

	local mod = Instance.new("ModuleScript")
	mod.Name = "Anims"
	mod.Source = 'return { Punch = "rbxassetid://1111111", Dash = 3333333, Speed = 16 }'
	mod.Parent = rs
	local plain = Instance.new("Script")
	plain.Source = "print('no ids here')"
	plain.Parent = game:GetService("ServerScriptService")

	-- Not scanned: a service outside the list.
	local other = Instance.new("Animation")
	other.AnimationId = "rbxassetid://9999999"
	other.Parent = game:GetService("CoreGui")

	return game, { punch = punch, kick = kick, mod = mod, empty = empty }
end

-- GetDescendants order isn't guaranteed, so compare ids sorted.
local function sorted(list)
	local copy = table.clone(list)
	table.sort(copy)
	return copy
end

local function fakeDeps()
	local log = {}
	local undoStack = {}
	local deps = {
		getSource = function(inst)
			return inst.Source
		end,
		setSource = function(inst, value)
			inst.Source = value
		end,
		beginRecording = function(name)
			table.insert(log, "begin " .. name)
			return name
		end,
		finishRecording = function(id)
			table.insert(log, "finish " .. tostring(id))
			table.insert(undoStack, id)
		end,
		canUndo = function()
			local top = undoStack[#undoStack]
			return top ~= nil, top
		end,
		undo = function()
			table.insert(log, "undo")
			table.remove(undoStack)
		end,
	}
	return deps, log
end

test("scan finds animation objects and script ids", function()
	local game, _ = makePlace()
	local deps = fakeDeps()
	local r = Scanner.scan(game, true, deps.getSource)
	T.list(sorted(r.ids), { "1111111", "2222222", "3333333" })
	T.eq(r.animationCount, 2, "animations")
	T.eq(r.scriptCount, 1, "scripts")
	T.eq(r.names["1111111"], "Punch", "name hint")
	T.eq(r.names["2222222"], nil, "default name gives no hint")
end)

test("scanning a selection covers only those objects and what's inside them", function()
	local game, refs = makePlace()
	local deps = fakeDeps()
	local r = Scanner.scanSelection({ refs.punch }, true, deps.getSource)
	T.list(r.ids, { "1111111" })
	T.eq(r.animationCount, 1, "one animation")
	local rig = refs.punch.Parent
	r = Scanner.scanSelection({ rig }, true, deps.getSource)
	T.list(sorted(r.ids), { "1111111", "2222222" })
	T.eq(r.scriptCount, 0, "the module isn't selected")
	r = Scanner.scanSelection({ rig, refs.mod }, true, deps.getSource)
	T.list(sorted(r.ids), { "1111111", "2222222", "3333333" })
end)

test("a selection holding a model and a part of it counts the part once", function()
	local game, refs = makePlace()
	local deps = fakeDeps()
	local r = Scanner.scanSelection({ refs.punch, refs.punch.Parent }, true, deps.getSource)
	T.eq(r.animationCount, 2, "punch once, kick once")
	T.eq(#r.refs, 2, "two refs")
end)

test("an empty selection finds nothing", function()
	local deps = fakeDeps()
	local r = Scanner.scanSelection({}, true, deps.getSource)
	T.eq(#r.ids, 0, "no ids")
end)

test("scan without bare numbers skips the number-only id", function()
	local game, _ = makePlace()
	local deps = fakeDeps()
	local r = Scanner.scan(game, false, deps.getSource)
	T.list(sorted(r.ids), { "1111111", "2222222" })
end)

test("apply replaces ids in place inside one recording", function()
	local game, p = makePlace()
	local deps, log = fakeDeps()
	local scan = Scanner.scan(game, true, deps.getSource)
	local map = { ["1111111"] = "5000001", ["3333333"] = "5000003" } -- 2222222 failed to upload
	local rec = Applier.apply(scan, map, true, deps)
	T.eq(p.punch.AnimationId, "rbxassetid://5000001")
	T.eq(p.kick.AnimationId, "http://www.roblox.com/asset/?id=2222222", "unmapped id untouched")
	T.eq(p.mod.Source, 'return { Punch = "rbxassetid://5000001", Dash = 5000003, Speed = 16 }')
	T.eq(rec.animations, 1)
	T.eq(rec.scripts, 1)
	T.eq(rec.replacements, 3)
	T.eq(#rec.errors, 0)
	T.list(log, { "begin " .. Applier.WAYPOINT, "finish " .. Applier.WAYPOINT })
end)

test("undo uses ChangeHistoryService when our waypoint is on top, then restores", function()
	local game, p = makePlace()
	local deps, log = fakeDeps()
	local scan = Scanner.scan(game, true, deps.getSource)
	local rec = Applier.apply(scan, { ["1111111"] = "5000001", ["3333333"] = "5000003" }, true, deps)
	local restored, skipped = Applier.undo(rec, deps)
	T.eq(log[3], "undo", "called ChangeHistoryService:Undo()")
	T.eq(p.punch.AnimationId, "rbxassetid://1111111")
	T.eq(p.mod.Source, 'return { Punch = "rbxassetid://1111111", Dash = 3333333, Speed = 16 }')
	T.eq(restored, 2)
	T.eq(skipped, 0)
end)

test("undo leaves hand edits made after the spoof alone", function()
	local game, p = makePlace()
	local deps, log = fakeDeps()
	local scan = Scanner.scan(game, true, deps.getSource)
	local rec = Applier.apply(scan, { ["1111111"] = "5000001", ["3333333"] = "5000003" }, true, deps)
	-- The user edits the module afterwards; our waypoint is no longer on top.
	p.mod.Source = "return {}"
	deps.finishRecording("someone else's change")
	local restored, skipped = Applier.undo(rec, deps)
	for _, line in log do
		assert(line ~= "undo", "must not call Undo() when another waypoint is on top")
	end
	T.eq(p.punch.AnimationId, "rbxassetid://1111111", "animation restored by hand")
	T.eq(p.mod.Source, "return {}", "hand edit kept")
	T.eq(restored, 1)
	T.eq(skipped, 1)
end)

test("apply skips instances deleted since the scan", function()
	local game, p = makePlace()
	local deps = fakeDeps()
	local scan = Scanner.scan(game, true, deps.getSource)
	p.punch.Parent = nil
	local rec = Applier.apply(scan, { ["1111111"] = "5000001" }, true, deps)
	T.eq(p.punch.AnimationId, "rbxassetid://1111111")
	T.eq(rec.replacements, 1, "only the script")
end)

return cases
