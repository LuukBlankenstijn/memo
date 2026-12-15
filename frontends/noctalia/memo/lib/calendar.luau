--!nonstrict
local calendar = {}

calendar.MONTHS = {
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
}
calendar.WEEKDAYS = { "Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun" }

local DAYS = { 31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31 }
local SAKAMOTO = { 0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4 }

function calendar.daysInMonth(year, month)
    local leap = (year % 4 == 0 and year % 100 ~= 0) or year % 400 == 0
    return (month == 2 and leap) and 29 or DAYS[month]
end

local function isoWeekday(year, month, day)
    local y = month < 3 and year - 1 or year
    local sunday0 = (y + y // 4 - y // 100 + y // 400 + SAKAMOTO[month] + day) % 7
    return sunday0 == 0 and 7 or sunday0
end

function calendar.shiftMonth(year, month, delta)
    local index = year * 12 + (month - 1) + delta
    return index // 12, index % 12 + 1
end

function calendar.monthGrid(year, month)
    local weeks, week = {}, {}
    for _ = 2, isoWeekday(year, month, 1) do
        table.insert(week, 0)
    end
    for day = 1, calendar.daysInMonth(year, month) do
        table.insert(week, day)
        if #week == 7 then
            table.insert(weeks, week)
            week = {}
        end
    end
    if #week > 0 then
        while #week < 7 do
            table.insert(week, 0)
        end
        table.insert(weeks, week)
    end
    return weeks
end

function calendar.parse(value)
    local y, m, d, h, mi = value:match("^(%d+)-(%d+)-(%d+)T(%d+):(%d+)")
    if y ~= nil then
        return { year = tonumber(y), month = tonumber(m), day = tonumber(d), hour = tonumber(h), minute = tonumber(mi), allDay = false }
    end
    y, m, d = value:match("^(%d+)-(%d+)-(%d+)")
    return { year = tonumber(y), month = tonumber(m), day = tonumber(d), hour = 9, minute = 0, allDay = true }
end

function calendar.inMinutes(minutes)
    local now = os.date("*t", os.time() + minutes * 60)
    return { year = now.year, month = now.month, day = now.day, hour = now.hour, minute = now.min, allDay = false }
end

function calendar.format(draft)
    local date = string.format("%04d-%02d-%02d", draft.year, draft.month, draft.day)
    if draft.allDay then
        return date
    end
    return date .. string.format("T%02d:%02d", draft.hour, draft.minute)
end

function calendar.isPast(draft)
    if draft.allDay then
        return calendar.format(draft) < os.date("%Y-%m-%d")
    end
    return calendar.format(draft) <= os.date("%Y-%m-%dT%H:%M")
end

function calendar.secondsUntil(value)
    local moment, now = calendar.parse(value), os.date("*t")
    local at = os.time({ year = moment.year, month = moment.month, day = moment.day, hour = moment.hour, min = moment.minute, sec = 0 })
    return at - os.time({ year = now.year, month = now.month, day = now.day, hour = now.hour, min = now.min, sec = now.sec })
end

return calendar
