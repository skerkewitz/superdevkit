-- Mesen script for dev/check_example.sh: plays an example with the input of its check.txt and
-- checks what only the console shows: every byte written into VRAM, CGRAM or OAM must arrive
-- inside a vertical blank or with the screen off (the PPU drops it otherwise). Takes screenshots.
--
-- It counts in ticks, not frames: a tick is one game_tick, which the library's main loop ends
-- with a write of 0 to $21FD; a tick that takes longer than a frame makes the console fall
-- behind the frames, and counting ticks keeps the run the same as on the desktop, where every
-- frame is one tick. example_input.txt (copied from examples/<name>/check.txt), one line each:
--   ticks N                     stop after N ticks
--   shot T                      a screenshot of the picture after tick T (example_shot_T.png)
--   press T1 T2 BUTTON ...      hold the buttons (a b x y l r start select up down left right)
--                               on pad 1 for the ticks T1 to T2 - 1 (counted from 0)
--   splash N                    a screenshot of frame N (from 1) of the splash screen, before
--                               the first tick (example_splash_N.png): the splash writes the
--                               brightness ($2100, the screen on) once a frame in the vertical
--                               blank, where everything before it only switches the screen off,
--                               so frame N is the Nth write with bit 7 clear; its picture is
--                               taken two frame ends on
--   sram H                      the cartridge's save RAM at power-on: its bytes in hex from the
--                               first on, the rest zero (written before the game starts)
-- Writes example_check.txt: lost bytes per frame, then "frames F ticks T lost L"; and
-- example_hashes.txt: the checksum of every tick, "tick hash" (hex), as the desktop's check writes
-- hashes.txt. The kit's main loop writes 0 to $21FD after each game_tick (1 once after game_init);
-- sdevkit_dbg_hash writes the address and size of what it names to $21FC (five bytes), and the
-- memory is read and hashed here (FNV-1a, 32 bits).
-- And example_sound.txt, the sound as the desktop's check writes sound.txt (lib/desktop), what the
-- CPU sends to the sound CPU (ADR-6G3E49C5), taken from its writes to the ports $2140-$2143. Until
-- the jump to the driver they follow the boot code's protocol (fullsnes; dampf.emu.Apu does the
-- same): a block starts with its address on ports 2 and 3, a non-zero byte on port 1 and a kick
-- on port 0 ($CC first, then 1 to 127 past the next index); byte n comes on port 1 with n on port
-- 0; a kick with 0 on port 1 jumps. After the jump every write to port 0 is a message to the
-- driver, a line with "init" before the first tick or the tick after which it came: port 1 below
-- $80 is a DSP write it passes on, port 1 (the register) and port 2 (the value) in hex; from $80 on
-- a command of Krautrecker's driver (ADR-6G3HKN6P): "play", "stop", the address of the next load
-- ($82, no line), a load ($83, the byte count on ports 2-3), whose bytes come three a message and
-- make "load AAAA NNNN H", H the FNV-1a of each byte with its address (dampf.emu.SoundLog). After
-- game_init "aram H": the FNV-1a of the bytes uploaded to $0200 and up, each its address (low,
-- high byte) and value, in the order sent.
local ok, err = pcall(function()
  local total, shots, presses, splash, sram = 600, {}, {}, {}, nil
  for line in io.lines("example_input.txt") do
    local w = {}
    for word in line:gmatch("%S+") do w[#w + 1] = word end
    if w[1] == "ticks" then total = tonumber(w[2])
    elseif w[1] == "sram" then sram = w[2]
    elseif w[1] == "shot" then shots[tonumber(w[2])] = true
    elseif w[1] == "splash" then splash[tonumber(w[2])] = true
    elseif w[1] == "press" then
      -- the buttons of every tick, worked out once: a recording of the desktop (lib/desktop,
      -- F11) has thousands of press lines; its "hash" and "mark" lines are not read here
      local from, to = tonumber(w[2]), tonumber(w[3])
      for t = math.max(from, 0), to - 1 do
        local held = presses[t]
        if not held then held = {}; presses[t] = held end
        for i = 4, #w do held[w[i]] = true end
      end
    end
  end
  -- the save RAM of the check, the rest zero, as on the desktop and in dampf's emulator
  local sramSize = emu.getMemorySize(emu.memType.snesSaveRam)
  if sram and #sram // 2 > sramSize then
    error("the check's sram line has " .. (#sram // 2) .. " bytes, the ROM's save RAM " .. sramSize)
  end
  for i = 0, sramSize - 1 do
    local v = 0
    if sram and i < #sram // 2 then v = tonumber(sram:sub(2 * i + 1, 2 * i + 2), 16) end
    emu.write(i, v, emu.memType.snesSaveRam)
  end
  local out = io.open("example_check.txt", "w")
  local hashes = io.open("example_hashes.txt", "w")
  local hash, hashBytes, hashTicks = 2166136261, {}, 0
  -- the ticks ended, and whether one has ended since the joypad was last read
  local frame, lost, ticks, shot_due, shot_wait, ended = 0, 0, 0, nil, 0, false
  local brightness_writes, splash_due, splash_wait = 0, nil, 0
  local sound, started, upload = io.open("example_sound.txt", "w"), false, 2166136261
  -- the ports as the CPU last wrote them, and the boot code's state
  local port, booted, inBlock, dest, index, count = { 0, 0, 0, 0 }, false, false, 0, 0, 0
  -- a load of Krautrecker's driver: its address, start, byte count, bytes still to come, hash
  local loadAddress, loadFrom, loadAt, loadCount, loadLeft, loadHash = 0, 0, 0, 0, 0, 0
  local function kick(value)
    if port[2] == 0 then booted = true; return end
    inBlock, dest, index, count = true, port[3] | (port[4] << 8), 0, 0
  end
  local function fnv(h, a, v)
    h = ((h ~ (a & 0xFF)) * 16777619) & 0xFFFFFFFF
    h = ((h ~ (a >> 8)) * 16777619) & 0xFFFFFFFF
    return ((h ~ v) * 16777619) & 0xFFFFFFFF
  end
  local function line(what)
    sound:write((started and tostring(hashTicks - 1) or "init") .. " " .. what .. "\n")
  end
  local function loaded()
    line(string.format("load %04x %04x %08x", loadFrom, loadCount, loadHash))
  end
  local function message(p1, p2, p3)
    if loadLeft > 0 then
      for _, b in ipairs({ p1, p2, p3 }) do
        if loadLeft > 0 then
          loadHash = fnv(loadHash, loadAt, b)
          loadAt = (loadAt + 1) & 0xFFFF
          loadLeft = loadLeft - 1
        end
      end
      if loadLeft == 0 then loaded() end
    elseif p1 < 0x80 then line(string.format("%02x %02x", p1, p2))
    elseif p1 == 0x80 then line("play")
    elseif p1 == 0x81 then line("stop")
    elseif p1 == 0x82 then loadAddress = p2 | (p3 << 8)
    elseif p1 == 0x83 then
      loadFrom, loadAt, loadCount, loadHash = loadAddress, loadAddress, p2 | (p3 << 8), 2166136261
      loadLeft = loadCount
      if loadCount == 0 then loaded() end
    else line(string.format("command %02x %02x %02x", p1, p2, p3)) end
  end
  emu.addMemoryCallback(function(addr, value)
    local p = addr - 0x2140
    port[p + 1] = value
    if p ~= 0 then return end
    if booted then
      message(port[2], port[3], port[4])
    elseif not inBlock then
      if value == 0xCC then kick(value) end
    elseif value == index then
      local a = (dest + count) & 0xFFFF
      if a >= 0x0200 then upload = fnv(upload, a, port[2]) end
      index = (index + 1) & 0xFF
      count = count + 1
    else
      local ahead = (value - index) & 0xFF
      if ahead >= 1 and ahead <= 127 then kick(value) end
    end
  end, emu.callbackType.write, 0x2140, 0x2143)
  emu.addMemoryCallback(function(addr, value)
    hashBytes[#hashBytes + 1] = value
    if #hashBytes == 5 then
      local a = hashBytes[1] | (hashBytes[2] << 8) | (hashBytes[3] << 16)
      local n = hashBytes[4] | (hashBytes[5] << 8)
      local h = hash
      for i = 0, n - 1 do
        h = ((h ~ emu.read(a + i, emu.memType.snesMemory)) * 16777619) & 0xFFFFFFFF
      end
      hash = h
      hashBytes = {}
    end
  end, emu.callbackType.write, 0x21FC, 0x21FC)
  emu.addMemoryCallback(function(addr, value)
    if value == 1 and not started then      -- game_init is done: what the uploads wrote
      sound:write(string.format("aram %08x\n", upload))
      started = true
    end
    if value == 0 and hashTicks < total then
      hashes:write(string.format("%d %08x\n", hashTicks, hash))
      hashTicks = hashTicks + 1
    end
    hash = 2166136261
    if value == 0 then                    -- a tick has ended
      ticks = ticks + 1
      ended = true
      -- its picture: game_vblank writes it at the next frame end, the frame after draws it, and
      -- the screenshot comes one frame end later still
      if shots[ticks] then shot_due = ticks; shot_wait = 3 end
    end
  end, emu.callbackType.write, 0x21FD, 0x21FD)
  -- The vertical blank runs from the end of a frame (scanline 225) to the start of the next one;
  -- the screen is off while bit 7 of INIDISP ($2100) is set. Kept as two flags: emu.getState()
  -- for every byte written made the check about fifty times slower.
  local vblank, screenOff = false, emu.getState()["ppu.forcedBlank"]
  emu.addEventCallback(function() vblank = false end, emu.eventType.startFrame)
  emu.addMemoryCallback(function(addr, value)
    screenOff = (value & 0x80) ~= 0
    if (value & 0x80) == 0 and ticks <= 0 then
      brightness_writes = brightness_writes + 1
      if splash[brightness_writes] then splash_due = brightness_writes; splash_wait = 2 end
    end
  end, emu.callbackType.write, 0x2100, 0x2100)
  local ports = { [0x2104] = "OAM", [0x2118] = "VRAM", [0x2119] = "VRAM", [0x2122] = "CGRAM" }
  local lostNow = {}
  emu.addMemoryCallback(function(addr, value)
    local what = ports[addr]
    if not what or vblank or screenOff then return end
    lost = lost + 1
    lostNow[what] = (lostNow[what] or 0) + 1
  end, emu.callbackType.write, 0x2104, 0x2122)
  emu.addEventCallback(function()
    -- the joypad is read at the start of the vertical blank; the next tick reads it after its
    -- game_vblank: the tick after the ones ended, or after the one still running
    local input = {}
    for b in pairs(presses[ended and ticks or ticks + 1] or {}) do input[b] = true end
    emu.setInput(input, 0)
    ended = false
  end, emu.eventType.inputPolled)
  emu.addEventCallback(function()
    vblank = true
    for what, n in pairs(lostNow) do
      out:write(string.format("lost frame %d: %d bytes of %s\n", frame, n, what))
    end
    lostNow = {}
    frame = frame + 1
    if splash_due then                    -- the frame drawn with the splash's Nth brightness
      splash_wait = splash_wait - 1
      if splash_wait == 0 then
        local png = io.open(string.format("example_splash_%d.png", splash_due), "wb")
        png:write(emu.takeScreenshot()); png:close()
        splash_due = nil
      end
    end
    if shot_due then                      -- the frame drawn after tick T's vertical blank
      shot_wait = shot_wait - 1
      if shot_wait == 0 then
        local png = io.open(string.format("example_shot_%d.png", shot_due), "wb")
        png:write(emu.takeScreenshot()); png:close()
        shot_due = nil
      end
    end
    if ticks >= total and not shot_due then
      out:write(string.format("frames %d ticks %d lost %d\n", frame, ticks, lost))
      out:close()
      hashes:close()
      sound:close()
      emu.stop(0)
    end
  end, emu.eventType.endFrame)
end)
if not ok then
  local f = io.open("example_check.txt", "w"); f:write("lua error: " .. tostring(err) .. "\n"); f:close(); emu.stop(1)
end
