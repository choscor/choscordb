#pragma once

class QTableView;

namespace choscordb {
namespace design {
class ResultTableDelegate;
}
design::ResultTableDelegate* configureFieldTable(QTableView& table);
}
