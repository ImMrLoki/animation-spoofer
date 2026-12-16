--!strict
-- Puts the new ids in place, and takes them back out again (undo).
-- Studio-specific calls (script editing, ChangeHistoryService) come in through
-- `deps`, so this module also runs under Lune with fakes.

local Ids = if script then require(script.Parent.Ids) else require("./Ids")

local Applier = {}

Applier.WAYPOINT = "Animation Spoofer: replace ids"
Applier.UNDO_WAYPOINT = "Animation Spoofer: undo"

export type Deps = {
	getSource: (Instance) -> string,
	setSource: (Instance, string) -> (),
	beginRecording: (string) -> any,
	finishRecording: (any) -> (),
	canUndo: () -> (boolean, string?),
	undo: () -> (),
}

export type Entry = {
	instance: Instance,
	property: string, -- "AnimationId" | "Source"
	old: string,
	new: string,
}

export type Record = {
	entries: { Entry },
	animations: number,
	scripts: number,
	replacements: number,
	errors: { string },
}

local function read(entry: Entry, deps: Deps): string?
	local ok, value = pcall(function()
		if entry.property == "AnimationId" then
			return (entry.instance :: Animation).AnimationId
		end
		return deps.getSource(entry.instance)
	end)
	return if ok then value else nil
end

local function write(inst: Instance, property: string, value: string, deps: Deps)
	if property == "AnimationId" then
		(inst :: Animation).AnimationId = value
	else
		deps.setSource(inst, value)
	end
end

-- scan: a Scanner result. map: old id -> new id.
function Applier.apply(scan: any, map: { [string]: string }, includeBare: boolean, deps: Deps): Record
	local record: Record = { entries = {}, animations = 0, scripts = 0, replacements = 0, errors = {} }
	local recording = deps.beginRecording(Applier.WAYPOINT)

	for _, ref in scan.refs do
		local inst: Instance = ref.instance
		if inst.Parent == nil then
			continue -- deleted since the scan
		end
		local ok, err = pcall(function()
			if ref.kind == "animation" then
				local current = (inst :: Animation).AnimationId
				local id = Ids.parseAnimationId(current)
				local new = id and map[id]
				if new then
					local value = Ids.formatAnimationId(new)
					write(inst, "AnimationId", value, deps)
					table.insert(record.entries, { instance = inst, property = "AnimationId", old = current, new = value })
					record.animations += 1
					record.replacements += 1
				end
			else
				local current = deps.getSource(inst)
				local value, count = Ids.replace(current, map, includeBare)
				if count > 0 then
					write(inst, "Source", value, deps)
					table.insert(record.entries, { instance = inst, property = "Source", old = current, new = value })
					record.scripts += 1
					record.replacements += count
				end
			end
		end)
		if not ok then
			table.insert(record.errors, inst:GetFullName() .. ": " .. tostring(err))
		end
	end

	deps.finishRecording(recording)
	return record
end

-- Undoes a spoof. Uses ChangeHistoryService's own undo when our waypoint is
-- still the latest one, then restores anything still holding a new value.
-- Values changed by hand since the spoof are left alone.
function Applier.undo(record: Record, deps: Deps): (number, number)
	local okCan, can, name = pcall(deps.canUndo)
	if okCan and can and name == Applier.WAYPOINT then
		pcall(deps.undo)
	end

	local restored, skipped = 0, 0
	local recording = deps.beginRecording(Applier.UNDO_WAYPOINT)
	for _, entry in record.entries do
		local current = read(entry, deps)
		if entry.instance.Parent == nil or current == nil then
			skipped += 1
		elseif current == entry.old then
			restored += 1
		elseif current == entry.new then
			local ok = pcall(write, entry.instance, entry.property, entry.old, deps)
			if ok then
				restored += 1
			else
				skipped += 1
			end
		else
			skipped += 1
		end
	end
	deps.finishRecording(recording)
	return restored, skipped
end

return Applier
