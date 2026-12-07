on run argv
    set parentID to item 1 of argv
    set viewerCommand to quoted form of (item 2 of argv) & " play --name " & quoted form of (item 4 of argv)
    if (count argv) > 6 then set viewerCommand to viewerCommand & " " & quoted form of (item 7 of argv)
    tell application "Ghostty"
        set anchor to terminal id parentID
        set cfg to new surface configuration
        set initial working directory of cfg to item 3 of argv
        set environment variables of cfg to {"EASEL_SESSIONS_DIR=" & (item 5 of argv), "EASEL_OPEN_ANCHOR=" & (item 6 of argv)}
        set wait after command of cfg to false
        set command of cfg to viewerCommand
        set previousID to missing value
        if frontmost then set previousID to id of focused terminal of selected tab of front window
        set viewer to split anchor direction right with configuration cfg
        if previousID is not missing value and frontmost then
            set currentTab to selected tab of front window
            set currentID to id of focused terminal of currentTab
            -- Ghostty can select the new split after this command returns. Queue the
            -- restore even if the source tab still reports its previous surface.
            if currentID is (id of viewer) or (currentID is previousID and (id of every terminal of currentTab) contains parentID) then
                focus terminal id previousID
            end if
        end if
        return id of viewer
    end tell
end run
