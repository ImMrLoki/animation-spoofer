--!strict
-- Walks a place (or any instance) and collects animation ids from
-- Animation.AnimationId and from scripts' source text.

local Ids = if script then require(script.Parent.Ids) else require("./Ids")

local Scanner = {}

-- Only places a game's own content lives. Never CoreGui, plugins and so on.
Scanner.SERVICES = {
	"Workspace",
	"ReplicatedFirst",
	"ReplicatedStorage",
	"ServerScriptService",
	"ServerStorage",
	"StarterGui",
	"StarterPack",
	"StarterPlayer",
	"Lighting",
	"SoundService",
	"Teams",
	"Chat",
	"TextChatService",
}

export type Ref = {
	kind: string, -- "animation" | "script"
	instance: Instance,
	ids: { string },
}

export type ScanResult = {
	ids: { string },
	refs: { Ref },
	animationCount: number,
	scriptCount: number,
	names: { [string]: string },
}

local function roots(root: Instance): { Instance }
	if root:IsA("DataModel") then
		local out = {}
		for _, className in Scanner.SERVICES do
			local ok, service = pcall(function()
				return root:FindFirstChildOfClass(className)
			end)
			if ok and service then
				table.insert(out, service)
			end
		end
		return out
	end
	return { root }
end

function Scanner.scan(root: Instance, includeBare: boolean, getSource: (Instance) -> string): ScanResult
	local result: ScanResult = { ids = {}, refs = {}, animationCount = 0, scriptCount = 0, names = {} }
	local seen: { [string]: boolean } = {}

	local function add(id: string)
		if not seen[id] then
			seen[id] = true
			table.insert(result.ids, id)
		end
	end

	local function visit(inst: Instance)
		if inst:IsA("Animation") then
			local okRead, value = pcall(function()
				return (inst :: Animation).AnimationId
			end)
			local id = if okRead and type(value) == "string" then Ids.parseAnimationId(value) else nil
			if id then
				add(id)
				result.animationCount += 1
				table.insert(result.refs, { kind = "animation", instance = inst, ids = { id } })
				if inst.Name ~= "Animation" and result.names[id] == nil then
					result.names[id] = inst.Name
				end
			end
		elseif inst:IsA("LuaSourceContainer") then
			local ok, source = pcall(getSource, inst)
			if ok and type(source) == "string" then
				local found = Ids.scan(source, includeBare)
				if #found > 0 then
					for _, id in found do
						add(id)
					end
					result.scriptCount += 1
					table.insert(result.refs, { kind = "script", instance = inst, ids = found })
				end
			end
		end
	end

	for _, container in roots(root) do
		visit(container)
		local ok, descendants = pcall(function()
			return container:GetDescendants()
		end)
		if ok then
			for _, inst in descendants do
				visit(inst)
			end
		end
	end
	return result
end

return Scanner
