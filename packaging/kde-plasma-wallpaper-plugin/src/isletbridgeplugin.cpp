#include "isletbridgeplugin.h"
#include "isletbridgeitem.h"

#include <QtQml/qqml.h>

void IsletBridgePlugin::registerTypes(const char *uri)
{
    qmlRegisterType<IsletBridgeItem>(uri, 1, 0, "IsletBridgeItem");
}
