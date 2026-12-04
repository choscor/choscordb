#pragma once

#include "bridge/result_cell.h"

namespace choscordb {
struct ColumnDto;

ResultColumn resultColumn(const ColumnDto& column);
}
