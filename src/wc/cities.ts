import { LOCAL_TZ } from './time'
import { getLang, tr } from './i18n'

/** Русские названия популярных зон: [город, страна]. Остальные зоны получают имя из IANA-идентификатора. */
const RU: Record<string, [string, string]> = {
  UTC: ['UTC', 'Всемирное время'],
  'Europe/Moscow': ['Москва', 'Россия'],
  'Europe/Kaliningrad': ['Калининград', 'Россия'],
  'Europe/Samara': ['Самара', 'Россия'],
  'Europe/Volgograd': ['Волгоград', 'Россия'],
  'Asia/Yekaterinburg': ['Екатеринбург', 'Россия'],
  'Asia/Omsk': ['Омск', 'Россия'],
  'Asia/Novosibirsk': ['Новосибирск', 'Россия'],
  'Asia/Krasnoyarsk': ['Красноярск', 'Россия'],
  'Asia/Irkutsk': ['Иркутск', 'Россия'],
  'Asia/Yakutsk': ['Якутск', 'Россия'],
  'Asia/Vladivostok': ['Владивосток', 'Россия'],
  'Asia/Magadan': ['Магадан', 'Россия'],
  'Asia/Kamchatka': ['Петропавловск-Камчатский', 'Россия'],
  'Europe/Minsk': ['Минск', 'Беларусь'],
  'Europe/Kyiv': ['Киев', 'Украина'],
  'Europe/Kiev': ['Киев', 'Украина'],
  'Europe/Chisinau': ['Кишинёв', 'Молдова'],
  'Asia/Almaty': ['Алматы', 'Казахстан'],
  'Asia/Tashkent': ['Ташкент', 'Узбекистан'],
  'Asia/Bishkek': ['Бишкек', 'Киргизия'],
  'Asia/Dushanbe': ['Душанбе', 'Таджикистан'],
  'Asia/Ashgabat': ['Ашхабад', 'Туркменистан'],
  'Asia/Baku': ['Баку', 'Азербайджан'],
  'Asia/Tbilisi': ['Тбилиси', 'Грузия'],
  'Asia/Yerevan': ['Ереван', 'Армения'],
  'Europe/London': ['Лондон', 'Великобритания'],
  'Europe/Dublin': ['Дублин', 'Ирландия'],
  'Europe/Lisbon': ['Лиссабон', 'Португалия'],
  'Europe/Madrid': ['Мадрид', 'Испания'],
  'Europe/Paris': ['Париж', 'Франция'],
  'Europe/Brussels': ['Брюссель', 'Бельгия'],
  'Europe/Amsterdam': ['Амстердам', 'Нидерланды'],
  'Europe/Berlin': ['Берлин', 'Германия'],
  'Europe/Zurich': ['Цюрих', 'Швейцария'],
  'Europe/Rome': ['Рим', 'Италия'],
  'Europe/Vienna': ['Вена', 'Австрия'],
  'Europe/Prague': ['Прага', 'Чехия'],
  'Europe/Warsaw': ['Варшава', 'Польша'],
  'Europe/Budapest': ['Будапешт', 'Венгрия'],
  'Europe/Stockholm': ['Стокгольм', 'Швеция'],
  'Europe/Oslo': ['Осло', 'Норвегия'],
  'Europe/Copenhagen': ['Копенгаген', 'Дания'],
  'Europe/Helsinki': ['Хельсинки', 'Финляндия'],
  'Europe/Tallinn': ['Таллин', 'Эстония'],
  'Europe/Riga': ['Рига', 'Латвия'],
  'Europe/Vilnius': ['Вильнюс', 'Литва'],
  'Europe/Athens': ['Афины', 'Греция'],
  'Europe/Bucharest': ['Бухарест', 'Румыния'],
  'Europe/Sofia': ['София', 'Болгария'],
  'Europe/Belgrade': ['Белград', 'Сербия'],
  'Europe/Istanbul': ['Стамбул', 'Турция'],
  'Asia/Jerusalem': ['Иерусалим', 'Израиль'],
  'Asia/Dubai': ['Дубай', 'ОАЭ'],
  'Asia/Riyadh': ['Эр-Рияд', 'Саудовская Аравия'],
  'Asia/Tehran': ['Тегеран', 'Иран'],
  'Africa/Cairo': ['Каир', 'Египет'],
  'Africa/Johannesburg': ['Йоханнесбург', 'ЮАР'],
  'Africa/Lagos': ['Лагос', 'Нигерия'],
  'Africa/Nairobi': ['Найроби', 'Кения'],
  'Asia/Karachi': ['Карачи', 'Пакистан'],
  'Asia/Kolkata': ['Мумбаи / Дели', 'Индия'],
  'Asia/Calcutta': ['Мумбаи / Дели', 'Индия'],
  'Asia/Kathmandu': ['Катманду', 'Непал'],
  'Asia/Dhaka': ['Дакка', 'Бангладеш'],
  'Asia/Bangkok': ['Бангкок', 'Таиланд'],
  'Asia/Ho_Chi_Minh': ['Хошимин', 'Вьетнам'],
  'Asia/Jakarta': ['Джакарта', 'Индонезия'],
  'Asia/Singapore': ['Сингапур', 'Сингапур'],
  'Asia/Kuala_Lumpur': ['Куала-Лумпур', 'Малайзия'],
  'Asia/Manila': ['Манила', 'Филиппины'],
  'Asia/Shanghai': ['Пекин / Шанхай', 'Китай'],
  'Asia/Hong_Kong': ['Гонконг', 'Китай'],
  'Asia/Taipei': ['Тайбэй', 'Тайвань'],
  'Asia/Seoul': ['Сеул', 'Южная Корея'],
  'Asia/Tokyo': ['Токио', 'Япония'],
  'Australia/Perth': ['Перт', 'Австралия'],
  'Australia/Adelaide': ['Аделаида', 'Австралия'],
  'Australia/Brisbane': ['Брисбен', 'Австралия'],
  'Australia/Sydney': ['Сидней', 'Австралия'],
  'Australia/Melbourne': ['Мельбурн', 'Австралия'],
  'Pacific/Auckland': ['Окленд', 'Новая Зеландия'],
  'Pacific/Honolulu': ['Гонолулу', 'США'],
  'America/Anchorage': ['Анкоридж', 'США'],
  'America/Los_Angeles': ['Лос-Анджелес', 'США'],
  'America/Vancouver': ['Ванкувер', 'Канада'],
  'America/Denver': ['Денвер', 'США'],
  'America/Phoenix': ['Финикс', 'США'],
  'America/Chicago': ['Чикаго', 'США'],
  'America/Mexico_City': ['Мехико', 'Мексика'],
  'America/New_York': ['Нью-Йорк', 'США'],
  'America/Toronto': ['Торонто', 'Канада'],
  'America/Bogota': ['Богота', 'Колумбия'],
  'America/Lima': ['Лима', 'Перу'],
  'America/Santiago': ['Сантьяго', 'Чили'],
  'America/Caracas': ['Каракас', 'Венесуэла'],
  'America/Sao_Paulo': ['Сан-Паулу', 'Бразилия'],
  'America/Argentina/Buenos_Aires': ['Буэнос-Айрес', 'Аргентина'],
  'America/Buenos_Aires': ['Буэнос-Айрес', 'Аргентина'],
  'Atlantic/Reykjavik': ['Рейкьявик', 'Исландия']
}

/** «America/Argentina/Buenos_Aires» → «Buenos Aires» */
function fromId(tz: string): string {
  // В Etc/GMT±N знак инвертирован по POSIX: Etc/GMT-2 — это UTC+2
  const etc = tz.match(/^Etc\/GMT([+-])(\d+)$/)
  if (etc) return `UTC${etc[1] === '-' ? '+' : '−'}${etc[2]}`
  if (/^Etc\/(UTC|UCT|GMT|Zulu|Universal|Greenwich)$/.test(tz)) return 'UTC'
  const last = tz.split('/').pop() ?? tz
  return last.replace(/_/g, ' ')
}

/** Английские имена там, где последняя часть IANA-идентификатора неудачна */
const EN_CITY: Record<string, string> = {
  UTC: 'UTC',
  'Asia/Kolkata': 'Mumbai / Delhi',
  'Asia/Calcutta': 'Mumbai / Delhi',
  'Asia/Shanghai': 'Beijing / Shanghai',
  'Europe/Kiev': 'Kyiv',
  'Asia/Ho_Chi_Minh': 'Ho Chi Minh City',
  'Asia/Kamchatka': 'Petropavlovsk-Kamchatsky'
}

export function cityName(tz: string): string {
  if (getLang() === 'en') return EN_CITY[tz] ?? fromId(tz)
  return RU[tz]?.[0] ?? fromId(tz)
}

export function countryName(tz: string): string {
  const ru = RU[tz]?.[1]
  if (ru) return tr(ru)
  return tz.split('/')[0].replace(/_/g, ' ')
}

/** Имя для карточки: пользовательское → русское → из IANA */
export function displayName(tz: string, customLabel: string): string {
  if (customLabel.trim()) return customLabel.trim()
  return cityName(tz)
}

export function localDisplayName(customLabel: string): string {
  return customLabel.trim() || tr('Местное время · {city}', { city: cityName(LOCAL_TZ) })
}
