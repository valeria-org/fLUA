local ffi = require("ffi")
local function constants()
    return 123456789012345LL, 123456789012345ULL, 1.25 + 2.5i,
        {1, false, "abc", key = "value", [12] = 3.5}, -1, 1.25
end
return constants()
