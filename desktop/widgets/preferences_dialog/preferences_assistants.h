#pragma once
#include <QObject>
class QCheckBox;
class QFormLayout;
namespace choscordb {
namespace design {
class DialogSections;
class StatusLine;
}
class DialogShell;
[[nodiscard]] QCheckBox* addAssistantSettings(DialogShell& dialog, design::DialogSections& sections,
                                              QFormLayout& form, design::StatusLine& status);
}
