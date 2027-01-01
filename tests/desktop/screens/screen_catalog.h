#pragma once

#include "screen_stage.h"
#include <functional>

namespace choscordb::test {
struct Screen {
    QString name;
    std::function<QString(ScreenStage&)> open;
};

[[nodiscard]] const QList<Screen>& mainScreens();
[[nodiscard]] const QList<Screen>& dialogScreens();
[[nodiscard]] QList<Screen> firstDialogScreens();
[[nodiscard]] QList<Screen> lastDialogScreens();
[[nodiscard]] QList<Screen> allScreens();
}
