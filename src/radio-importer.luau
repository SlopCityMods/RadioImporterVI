--!strict
-- Radio Importer: names, logos and song titles of the imported stations on the radio wheel.
-- Version 0.4: the name says which game a station is from.
-- RadioImporter.exe writes this file again whenever stations change, so edits here are lost.
-- plugins\RadioImporter.asi adds the stations and plays them.

type Station = { key: number, label: number, name: string, file: string, picture: string, songs: { { any } } }
local STATIONS: { Station } = {
    --STATIONS--
}

-- a song: when it starts in seconds, title, artist, then the game's text lines the plugin makes the wheel show for it
local index: { [number]: number } = {}
for i, s in STATIONS do
    index[s.key] = i
end

local function u32(b: buffer, at: number): number
    return buffer.readu32(b, at)
end

local function pointer(at: number): number
    local b: any = vise.memory.read(at, 8)
    return if b == nil then 0 else u32(b, 0) + u32(b, 4) * 4294967296
end

-- The plugin keeps a note 32 bytes behind the last row of the station name table: "RADIOIMP", the number of stations,
-- then for each one its key, the game's station it borrowed, where it is in milliseconds, and whether it is playing.
local note, noteSize = 0, 0
local lookAgain, looks = 0, 0
local function findNote()
    local base = tonumber(tostring(vise.native.call("VISE::_GAME_IMAGE_BASE", "->u64")))
    local manager = if base == nil then 0 else pointer(base + 0xAB5CDF8)
    if manager == 0 then
        return
    end
    local rows = pointer(manager + 8)
    local count: any = vise.memory.read(manager + 0x10, 2)
    if rows == 0 or count == nil then
        return
    end
    local at = rows + buffer.readu16(count, 0) * 24 + 32
    local b: any = vise.memory.read(at, 16)
    if b ~= nil and buffer.readstring(b, 0, 8) == "RADIOIMP" and u32(b, 8) <= 60 then
        note, noteSize = at, 16 + u32(b, 8) * 16
    end
end

-- The words of the song that is on and of the one after it are always in place, so the wheel never has to wait for them.
-- Not those of all songs: there is room for about 1000 lines, shared with other mods.
local ready: { { [any]: boolean } } = {}
for i in STATIONS do
    ready[i] = {}
end
local function put(line: number, words: string): (boolean, any)
    local ok, why = vise.gameui.text_set(line, if words == "" then " " else words)
    return ok == true, why
end
local said: { [any]: boolean } = {}
local function titles()
    if note == 0 then
        if vise.perf.now_ms() < lookAgain then
            return
        end
        looks += 1
        lookAgain = vise.perf.now_ms() + (if looks < 12 then 10000 else 300000) -- looking is slow, so not often
        findNote()
        if note == 0 then
            return
        end
    end
    local b: any = vise.memory.read(note, noteSize)
    if b == nil or buffer.readstring(b, 0, 8) ~= "RADIOIMP" then
        note = 0
        return
    end
    local changes = 0
    for at = 16, noteSize - 16, 16 do
        local i = index[u32(b, at)]
        if i ~= nil and changes < 4 then
            local songs = STATIONS[i].songs
            local seconds, now = u32(b, at + 8) / 1000, 1
            for k, song in songs do
                if seconds >= song[1] then
                    now = k
                end
            end
            local this, next = songs[now], songs[now % #songs + 1]
            for song in ready[i] do
                if song ~= this and song ~= next then
                    vise.gameui.text_clear(song[4])
                    vise.gameui.text_clear(song[5])
                    ready[i][song] = nil
                    changes += 1
                end
            end
            for _, song in { this, next } :: { any } do
                if not ready[i][song] then
                    local good, why = put(song[4], song[2])
                    if good then
                        good, why = put(song[5], song[3])
                    end
                    ready[i][song] = true
                    changes += 1
                    if not good and not said[song] then
                        said[song] = true
                        vise.log("radio importer: " .. STATIONS[i].name .. ": could not set the title " .. song[2] .. ": " .. tostring(why))
                    end
                end
            end
        end
    end
end

local named: { [number]: boolean } = {}
local pictures: { [number]: string } = {}
local tries, todo = 0, #STATIONS * 2
vise.on_tick(function(_dt)
    if not vise.native.available() then
        vise.wait(500)
        return
    end
    if type(vise.gameui) == "table" and vise.gameui.available() then
        local ok, err = pcall(titles)
        if not ok then
            note = 0
            if not said.error then
                said.error = true
                vise.log("radio importer: titles: " .. tostring(err))
            end
        end
    end
    if todo == 0 or tries >= 60 * #STATIONS or type(vise.gameui) ~= "table" or not vise.gameui.available() then
        vise.wait(500)
        return
    end
    -- one name and one logo a time, so the game does not stutter
    local i = tries % #STATIONS + 1
    tries += 1
    local s = STATIONS[i]
    if not named[i] and vise.gameui.text_set(s.label, s.name) == true then
        named[i] = true
        todo -= 1
    end
    if pictures[i] == nil then
        local key, err = vise.gameui.picture_load(s.file, s.picture)
        if type(key) == "string" then
            pictures[i] = key
            todo -= 1
        elseif tries > 59 * #STATIONS then
            vise.log("radio importer: no logo for " .. s.name .. ": " .. tostring(err))
        end
    end
    if todo == 0 then
        vise.log("radio importer: names and logos ready, " .. #STATIONS .. " stations")
    end
    vise.wait(if tries % #STATIONS == 0 then 1000 else 100)
end)

vise.on_unload(function(reason: string)
    if reason == "shutdown" or type(vise.gameui) ~= "table" then
        return
    end
    for i, s in STATIONS do
        for song in ready[i] do
            pcall(vise.gameui.text_clear, song[4])
            pcall(vise.gameui.text_clear, song[5])
        end
        pcall(vise.gameui.text_clear, s.label)
        if pictures[i] ~= nil then
            pcall(vise.gameui.picture_release, pictures[i])
        end
    end
end)
