(() => {
  'use strict'
  const byId = id => document.getElementById(id)
  const form = byId('search')
  const fields = byId('fields')
  const keyword = byId('keyword')
  const feedback = byId('feedback')
  const results = byId('results')
  const rooms = byId('rooms')
  const regions = byId('regions')
  const summary = byId('summary')
  const retry = byId('retry')
  const regionNames = new Map(Array.from(form.elements.region, r => [r.value, r.nextElementSibling.textContent]))
  const modes = new Map([['survival', '生存'], ['endless', '无尽'], ['wilderness', '荒野']])
  const seasons = new Map([['autumn', '秋季'], ['winter', '冬季'], ['spring', '春季'], ['summer', '夏季']])
  const invalidLink = '查询链接无效或已失效，请向服主索取完整的新链接。'
  let active, last, key

  function element(tag, text, className) {
    const node = document.createElement(tag)
    node.textContent = text
    if (className) node.className = className
    return node
  }

  function roomCard(row, region) {
    const card = element('article', '', 'room')
    const title = element('div', '', 'room-title')
    const online = Number.isInteger(row.connected) ? row.connected : '—'
    const capacity = Number.isInteger(row.maxConnections) ? row.maxConnections : '—'
    title.append(element('h3', row.name), element('span', '玩家 ' + online + ' / ' + capacity, 'count'))
    const meta = [regionNames.get(row.region)]
    if (row.port) meta.push('端口 ' + row.port)
    if (row.mode) meta.push(modes.get(row.mode) || row.mode)
    if (row.season) meta.push(seasons.get(row.season) || row.season)
    if (row.version) meta.push('版本 ' + row.version)
    const tags = element('div', '', 'tags')
    const tag = (text, style) => tags.append(element('span', text, style))
    if (region.state === 'stale') tag('上次记录', 'warn')
    else tag('大厅可见', 'fresh')
    if (capacity > 0 && online >= capacity) tag('已满员', 'warn')
    if (row.allowNewPlayers === false) tag('不接收新玩家', 'warn')
    if (row.paused) tag('已暂停')
    if (typeof row.password === 'boolean') tag(row.password ? '需要密码' : '无需密码')
    if (row.dedicated) tag('专用服务器')
    if (row.mods) tag('有模组')
    if (row.pvp) tag('PVP')
    card.append(title, element('p', meta.join(' · '), 'room-meta'), tags)
    return card
  }

  function regionInfo(info) {
    const stamp = info.checkedAt > 0 ? new Date(info.checkedAt * 1000).toLocaleString('zh-CN', {
      month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', second: '2-digit', hour12: false
    }) : ''
    const detail = info.state === 'error' ? '查询失败' :
      info.state === 'stale' ? '上次记录 ' + stamp : '更新于 ' + stamp
    return element('li', regionNames.get(info.region) + ' · ' + detail, info.state === 'ok' ? '' : 'warn')
  }

  function show(data, query) {
    if (data.protocol !== 1 || !Array.isArray(data.regions) || !Array.isArray(data.results) ||
        !Number.isSafeInteger(data.total) || data.total < 0 || !Number.isSafeInteger(data.page) ||
        data.page < 1 || data.pageSize !== 20 || data.results.length > Math.min(data.total, data.pageSize)) {
      throw Error()
    }
    const sources = new Map(data.regions.map(info => [info.region, info]))
    const selected = query.region === 'all' ? Array.from(regionNames.keys()).filter(r => r !== 'all') : [query.region]
    if (sources.size !== selected.length || selected.some(r => !sources.has(r)) ||
        data.regions.some(i => !['ok', 'stale', 'error'].includes(i.state)) ||
        data.results.some(row => !sources.has(row.region) || sources.get(row.region).state === 'error' ||
          typeof row.name !== 'string' || !row.name.trim())) throw Error()

    const unavailable = data.regions.every(r => r.state === 'error')
    const partial = data.regions.some(r => r.state !== 'ok')
    const updating = data.regions.some(r => r.refreshing)
    regions.replaceChildren(...data.regions.map(regionInfo))
    rooms.replaceChildren(...data.results.map(row => roomCard(row, sources.get(row.region))))
    const pages = Math.ceil(data.total / data.pageSize)
    summary.textContent = unavailable ? '大厅暂时不可用' :
      data.total ? '找到 ' + data.total + ' 个房间' : partial ? '未能确认房间状态' : '暂未找到房间'
    const empty = byId('empty')
    empty.hidden = data.results.length > 0
    if (!empty.hidden) {
      empty.textContent = unavailable ? '所选区域均未返回数据，请稍后重试。' :
        partial ? '大厅数据不完整，暂时无法判断是否已开服。' :
        data.page > 1 ? '大厅列表已变化，请返回第一页重新查询。' :
        '未搜到不代表服务器已关闭。可以缩短房间名、选择全部区域或稍后刷新。'
    }
    feedback.textContent = updating ? '大厅正在更新，请稍后刷新结果。' :
      partial && !unavailable ? '未能取得所有区域的最新数据，请核对下方更新时间。' : ''
    byId('hint').hidden = empty.hidden
    byId('pager').hidden = pages <= 1 && data.page === 1
    byId('previous').disabled = data.page <= 1
    byId('next').disabled = data.page >= pages
    byId('page').textContent = data.page + ' / ' + Math.max(pages, data.page)
    results.hidden = false
    if (query.paging) {
      summary.focus({preventScroll: true})
      summary.scrollIntoView({block: 'start'})
    }
  }

  function clear() {
    results.hidden = true
    rooms.replaceChildren()
    retry.hidden = true
    feedback.textContent = ''
    keyword.removeAttribute('aria-invalid')
  }

  function loadLink() {
    if (active) active.abort()
    active = last = undefined
    key = location.hash.slice(1)
    clear()
    form.removeAttribute('aria-busy')
    fields.disabled = !/^[a-f0-9]{64}$/.test(key)
    if (fields.disabled) feedback.textContent = invalidLink
  }

  async function search(page, refresh, paging = false) {
    if (active || fields.disabled) return
    clear()
    const value = keyword.value.trim()
    if (!value || Array.from(value).length > 64 || /[\u0000-\u001f\u007f-\u009f]/.test(value)) {
      feedback.textContent = '请输入 1 至 64 个字符的房间名。'
      keyword.setAttribute('aria-invalid', 'true')
      keyword.focus()
      return
    }
    const query = {region: form.elements.region.value, page, paging}
    last = query
    active = new AbortController()
    const request = active
    const timer = setTimeout(() => request.abort(), 20000)
    fields.disabled = true
    form.setAttribute('aria-busy', 'true')
    feedback.textContent = '正在查询大厅…'
    try {
      const response = await fetch('/search', {
        method: 'POST', mode: 'same-origin', credentials: 'omit', cache: 'no-store',
        redirect: 'error', referrerPolicy: 'no-referrer', signal: request.signal,
        headers: {'Content-Type': 'text/plain;charset=utf-8', Authorization: 'Bearer ' + key},
        body: ['search', query.region, page, refresh ? 1 : 0, value].join('\n')
      })
      if (request !== active) return
      if (response.status === 403 || response.status === 401) {
        key = ''
        feedback.textContent = invalidLink
      } else if (response.status === 429) {
        feedback.textContent = '查询过于频繁，请稍后重试。'
        retry.hidden = false
      } else if (!response.ok) {
        feedback.textContent = '大厅查询服务暂时不可用，请稍后重试。'
        retry.hidden = false
      } else {
        const data = await response.json()
        if (request !== active) return
        show(data, query)
        last.page = data.page
      }
    } catch {
      if (request !== active) return
      feedback.textContent = request.signal.aborted ? '查询超时，请稍后重试。' :
        '未能取得完整结果。请检查网络和查询链接后重试。'
      retry.hidden = false
    } finally {
      clearTimeout(timer)
      if (request === active) {
        active = undefined
        fields.disabled = !key
        form.removeAttribute('aria-busy')
      }
    }
  }

  form.addEventListener('input', clear)
  form.addEventListener('submit', event => {
    event.preventDefault()
    search(1, false)
  })
  retry.addEventListener('click', () => search(last.page, true, last.paging))
  byId('refresh').addEventListener('click', () => search(1, true))
  byId('previous').addEventListener('click', () => search(last.page - 1, false, true))
  byId('next').addEventListener('click', () => search(last.page + 1, false, true))
  window.addEventListener('hashchange', loadLink)
  loadLink()
})()
