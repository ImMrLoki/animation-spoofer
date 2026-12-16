--!strict
-- Finding and replacing asset ids in text. Pure Luau, no Roblox APIs, so it
-- runs under Lune for tests.
--
-- An id is found in two kinds of place:
--   "url":  right after rbxassetid://, ?id= / &id= or assetId= (always used)
--   "bare": a plain number of 7-19 digits standing on its own (optional,
--           for scripts that keep ids as numbers, e.g. { Punch = 507771019 })

local Ids = {}

local MIN_BARE = 7
local MAX_DIGITS = 19

local function isWordChar(c: string): boolean
	return c ~= "" and string.find(c, "^[%w_]$") ~= nil
end

local function isUrlContext(src: string, s: number): boolean
	local before = string.lower(string.sub(src, math.max(1, s - 16), s - 1))
	return string.find(before, "rbxassetid://$") ~= nil
		or string.find(before, "[?&]id=$") ~= nil
		or string.find(before, "assetid=$") ~= nil
end

export type Visit = (s: number, e: number, id: string, kind: string) -> ()

-- Calls visit(start, finish, id, kind) for every id in src, left to right.
function Ids.forEach(src: string, includeBare: boolean, visit: Visit)
	local pos = 1
	while true do
		local s, e = string.find(src, "%d+", pos)
		if not s or not e then
			break
		end
		local digits = string.sub(src, s, e)
		local prev = s > 1 and string.sub(src, s - 1, s - 1) or ""
		local nextc = string.sub(src, e + 1, e + 1)
		local nextNext = string.sub(src, e + 2, e + 2)
		local followedByWord = isWordChar(nextc)
		local followedByDecimal = nextc == "." and string.find(nextNext, "^%d$") ~= nil

		if #digits <= MAX_DIGITS and string.sub(digits, 1, 1) ~= "0" and not followedByWord then
			if isUrlContext(src, s) then
				visit(s, e, digits, "url")
			elseif
				includeBare
				and #digits >= MIN_BARE
				and not isWordChar(prev)
				and prev ~= "."
				and not followedByDecimal
			then
				visit(s, e, digits, "bare")
			end
		end
		pos = e + 1
	end
end

-- Unique ids found in src, in the order they first appear.
function Ids.scan(src: string, includeBare: boolean): { string }
	local out: { string } = {}
	local seen: { [string]: boolean } = {}
	Ids.forEach(src, includeBare, function(_, _, id, _)
		if not seen[id] then
			seen[id] = true
			table.insert(out, id)
		end
	end)
	return out
end

-- Replaces every found id that is a key of map. Returns the new text and how
-- many replacements were made.
function Ids.replace(src: string, map: { [string]: string }, includeBare: boolean): (string, number)
	local parts: { string } = {}
	local last = 1
	local count = 0
	Ids.forEach(src, includeBare, function(s, e, id, _)
		local new = map[id]
		if new then
			table.insert(parts, string.sub(src, last, s - 1))
			table.insert(parts, new)
			last = e + 1
			count += 1
		end
	end)
	if count == 0 then
		return src, 0
	end
	table.insert(parts, string.sub(src, last))
	return table.concat(parts), count
end

-- Reads an Animation.AnimationId value. Accepts rbxassetid://N, a plain N, and
-- roblox.com asset URLs (…/asset/?id=N, …/asset?id=N). Returns the id or nil.
function Ids.parseAnimationId(value: string): string?
	local v = string.lower((string.gsub(value, "^%s*(.-)%s*$", "%1")))
	local id = string.match(v, "^(%d+)$")
		or string.match(v, "^rbxassetid://(%d+)$")
	if not id and string.find(v, "^https?://[%w%.]*roblox%.com/") then
		id = string.match(v, "[?&]id=(%d+)$") or string.match(v, "[?&]id=(%d+)&")
	end
	if id and #id <= MAX_DIGITS and string.sub(id, 1, 1) ~= "0" then
		return id
	end
	return nil
end

function Ids.formatAnimationId(id: string): string
	return "rbxassetid://" .. id
end

return Ids
