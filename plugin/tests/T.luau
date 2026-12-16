-- Tiny test helpers.
local T = {}

function T.eq(actual: any, expected: any, label: string?)
	if actual ~= expected then
		error(`{label or "value"}: expected {tostring(expected)}, got {tostring(actual)}`, 2)
	end
end

function T.list(actual: { any }, expected: { any }, label: string?)
	local a = table.concat(actual, ",")
	local e = table.concat(expected, ",")
	if a ~= e then
		error(`{label or "list"}: expected [{e}], got [{a}]`, 2)
	end
end

function T.suite()
	local cases = {}
	local function test(name: string, fn: () -> ())
		table.insert(cases, { name = name, fn = fn })
	end
	return cases, test
end

return T
