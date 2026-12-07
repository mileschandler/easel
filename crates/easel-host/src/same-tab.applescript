on run argv
    set sourceID to item 1 of argv
    set viewerID to item 2 of argv
    tell application "Ghostty"
        repeat with w in windows
            repeat with tabRef in tabs of w
                set surfaceIDs to id of every terminal of tabRef
                if surfaceIDs contains sourceID then return surfaceIDs contains viewerID
            end repeat
        end repeat
        error "Ghostty source surface no longer exists"
    end tell
end run
