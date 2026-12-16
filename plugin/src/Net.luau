--!strict
-- Talks to the Animation Spoofer app on this PC (127.0.0.1 only). Studio asks
-- the user once to allow this plugin's HTTP requests to 127.0.0.1; that's
-- expected. No key or cookie ever passes through here.

local HttpService = game:GetService("HttpService")

local Net = {}

export type Result = {
	ok: boolean,
	status: number,
	data: any,
	error: string?,
}

function Net.explain(err: string): string
	local e = string.lower(err)
	if string.find(e, "connectfail") or string.find(e, "connect") or string.find(e, "refused") then
		return "Can't reach the Animation Spoofer app. Start AnimationSpoofer.exe and keep its window open."
	elseif string.find(e, "permission") or string.find(e, "not allowed") or string.find(e, "denied") or string.find(e, "enabled") then
		return "Studio blocked the request. Allow this plugin's HTTP access to 127.0.0.1 when Studio asks, or in Plugins > Manage Plugins."
	end
	return err
end

function Net.request(port: number, method: string, path: string, body: any?): Result
	local headers: { [string]: string } = { ["X-AnimationSpoofer"] = "plugin" }
	local request: { [string]: any } = {
		Url = `http://127.0.0.1:{port}{path}`,
		Method = method,
		Headers = headers,
	}
	if body ~= nil then
		headers["Content-Type"] = "application/json"
		request.Body = HttpService:JSONEncode(body)
	end

	local ok, response = pcall(function()
		return HttpService:RequestAsync(request :: any)
	end)
	if not ok then
		return { ok = false, status = 0, data = nil, error = Net.explain(tostring(response)) }
	end

	local data = nil
	pcall(function()
		data = HttpService:JSONDecode(response.Body)
	end)
	if response.Success then
		return { ok = true, status = response.StatusCode, data = data }
	end
	local message = if type(data) == "table" and type(data.error) == "string"
		then data.error
		else `HTTP {response.StatusCode}`
	return { ok = false, status = response.StatusCode, data = data, error = message }
end

return Net
