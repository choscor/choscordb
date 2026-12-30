#include "bridge/cell_transport.h"
#include "bridge/rust_text.h"
#include "models/result_table_model.h"

namespace choscordb {
ResultTableModel::CopyEvaluation ResultTableModel::evaluateCopy(CopySnapshot snapshot) {
    CopyRequestDto request;
    request.byte_budget = snapshot.byteBudget;
    request.valid_unicode = true;
    request.format = bridge_detail::toRust(snapshot.format);
    request.driver = bridge_detail::toRust(snapshot.driver);
    for (const auto& column : snapshot.columns)
        request.columns.push_back(bridge_detail::toRust(column));
    for (const auto& source : snapshot.sourceTables)
        request.source_tables.push_back(bridge_detail::toRust(source));
    for (auto& row : snapshot.rows) {
        CopyRowDto rowDto;
        for (auto& selected : row) {
            CopyCellDto cellDto;
            cellDto.selected = selected.has_value();
            if (selected) {
                cellDto.original =
                    bridge_detail::cellDto(selected->original, false, &request.valid_unicode);
                cellDto.has_resolved = selected->resolved.has_value();
                if (selected->resolved)
                    cellDto.resolved =
                        bridge_detail::cellDto(*selected->resolved, false, &request.valid_unicode);
                cellDto.inserted_omitted = selected->insertedOmitted;
            }
            rowDto.cells.push_back(std::move(cellDto));
        }
        request.rows.push_back(std::move(rowDto));
    }
    for (auto& resolution : snapshot.resolutions) {
        CopyResolutionDto resolutionDto;
        resolutionDto.has_original = resolution.original.has_value();
        if (resolution.original)
            resolutionDto.original =
                bridge_detail::cellDto(*resolution.original, false, &request.valid_unicode);
        resolutionDto.resolved =
            bridge_detail::cellDto(resolution.resolved, false, &request.valid_unicode);
        request.resolutions.push_back(std::move(resolutionDto));
    }
    const auto result = render_copy_policy(std::move(request));
    return {.text = bridge_detail::fromRust(result.text),
            .error = bridge_detail::fromRust(result.error)};
}
}
