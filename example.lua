-- 前面アプリと押した回数で分岐
if app == "Code.exe" then
    key("Ctrl+S")
elseif count % 2 == 1 then
    for i = 1, 3 do
        key("Right")
        if i < 3 then wait(100) end
    end
else
    key("Home")
end
