import QtQuick
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasmoid
import "islet"

WallpaperItem {
    id: root

    IsletBridgeItem {
        id: bridge
        anchors.fill: parent
    }
}
