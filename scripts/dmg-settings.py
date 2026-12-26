# Layout of the installer disk image, read by dmgbuild (see scripts/make-dmg.sh).
# The window opens on the app beside a shortcut to Applications; the picture
# behind them is drawn by scripts/make-dmg-background.swift, and the icon
# positions here must match the ones in that file.

import os.path

app = defines["app"]  # noqa: F821 - dmgbuild provides `defines`
app_name = os.path.basename(app)

format = "UDZO"
files = [app]
symlinks = {"Applications": "/Applications"}

# The disk wears the app's icon while it is mounted.
icon = defines["icon"]  # noqa: F821
background = defines["background"]  # noqa: F821

# 660 x 400 of content, plus the title bar.
window_rect = ((240, 160), (660, 428))
default_view = "icon-view"
show_status_bar = False
show_tab_view = False
show_toolbar = False
show_pathbar = False
show_sidebar = False

include_icon_view_settings = True
arrange_by = None
icon_size = 128
text_size = 13
label_pos = "bottom"
icon_locations = {
    app_name: (175, 190),
    "Applications": (485, 190),
}
