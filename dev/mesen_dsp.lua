-- Mesen script for RachaelDriverTest's recording (dev/record_mesen_dsp.sh): plays a .spc of a song
-- of Krautrecker's and writes every DSP write of the SPC700 with the tick of the driver it belongs
-- to, "tick reg value" (decimal, hex, hex), into mesen_dsp.txt, until the tick in mesen_dsp_ticks.txt,
-- then "end".
-- The tick is the driver's word at $0048 (driver release 1). Mesen calls the SPC700's callbacks
-- only when it plays a .spc, not in a ROM, so the check runs on the song alone.
local ticks = tonumber(io.open("mesen_dsp_ticks.txt"):read("l"))
local out = io.open("mesen_dsp.txt", "w")
local reg, done = 0, false
local function tick() return emu.read(0x48, emu.memType.spcRam) + emu.read(0x49, emu.memType.spcRam) * 256 end
emu.addMemoryCallback(function(address, value)
  if address == 0xF2 then reg = value return end
  if reg >= 0x80 then return end
  local t = tick()
  if t < ticks then out:write(string.format("%d %02x %02x\n", t, reg, value)) end
end, emu.callbackType.write, 0xF2, 0xF3, emu.cpuType.spc, emu.memType.spcMemory)
emu.addEventCallback(function()
  if done or tick() < ticks then return end
  done = true
  out:write("end\n")
  out:close()
  emu.stop(0)
end, emu.eventType.endFrame)
